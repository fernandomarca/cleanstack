//! Credential authentication guards: how an API token is stored (its SHA-256 hash,
//! never the token itself) and how repeated credential failures lock the endpoints
//! that check credentials — token issuing and, in a full-stack project, session
//! login, each with its own count.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

/// API tokens, as the reference's guard of the same name: a request's bearer token is
/// hashed and looked up by that hash, so a leaked database holds no usable token.
pub struct ApiTokens;

impl ApiTokens {
    pub fn hash(token: &str) -> String {
        hex::encode(Sha256::digest(token))
    }
}

/// Failed token attempts allowed per email and IP within the window, as the reference's
/// `Limit::per_minute(5)`.
const MAX_FAILURES: usize = 5;
const WINDOW: Duration = Duration::from_secs(60);

/// The lockout behind a credential endpoint (`POST /api/tokens`, and `POST /login`
/// in a full-stack project):
/// five failed attempts per email and IP lock it for a minute, and a success clears
/// the count. Each endpoint holds its own, as the reference keys its limiters apart,
/// so failing at one never locks the other.
///
/// The reference keeps this count in its cache (Redis or the database). Here the
/// count lives in this process's memory: it
/// resets on restart and is not shared between replicas, which makes it a brake on
/// guessing rather than a guarantee. The three operations mirror the reference's rate
/// limiter (`check`, `hit`, `clear`) so a shared store can replace the map behind them
/// when a shared store is worth it (ADR 0008) without touching the handlers. A
/// table was the alternative; an ephemeral throttle does not earn a migration and a
/// pruning job of its own.
#[derive(Default)]
pub struct CredentialLockout {
    failures: Mutex<HashMap<(String, String), VecDeque<Instant>>>,
}

impl CredentialLockout {
    /// `Err(retry_after)` when this email and IP are locked out.
    pub fn check(&self, email: &str, ip: &str) -> Result<(), Duration> {
        let mut failures = self.failures.lock().expect("the lockout lock is not poisoned");
        let key = (email.to_owned(), ip.to_owned());
        let recent = prune(failures.entry(key).or_default());
        if recent.len() >= MAX_FAILURES {
            let oldest = recent.front().expect("a locked-out key has failures");
            Err(WINDOW.saturating_sub(oldest.elapsed()))
        } else {
            Ok(())
        }
    }

    /// Records a failed attempt.
    pub fn hit(&self, email: &str, ip: &str) {
        let mut failures = self.failures.lock().expect("the lockout lock is not poisoned");
        let recent = prune(failures.entry((email.to_owned(), ip.to_owned())).or_default());
        recent.push_back(Instant::now());
    }

    /// Forgets the failures after a success.
    pub fn clear(&self, email: &str, ip: &str) {
        let mut failures = self.failures.lock().expect("the lockout lock is not poisoned");
        failures.remove(&(email.to_owned(), ip.to_owned()));
    }
}

/// Drops failures older than the window, returning what still counts.
fn prune(failures: &mut VecDeque<Instant>) -> &mut VecDeque<Instant> {
    while failures.front().is_some_and(|oldest| oldest.elapsed() >= WINDOW) {
        failures.pop_front();
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::CredentialLockout;

    #[test]
    fn five_failures_lock_and_a_success_clears() {
        let lockout = CredentialLockout::default();
        for _ in 0..4 {
            lockout.hit("jane@example.com", "127.0.0.1");
            assert!(lockout.check("jane@example.com", "127.0.0.1").is_ok());
        }
        lockout.hit("jane@example.com", "127.0.0.1");
        assert!(lockout.check("jane@example.com", "127.0.0.1").is_err());
        assert!(
            lockout.check("jane@example.com", "10.0.0.1").is_ok(),
            "another IP is a different key"
        );
        assert!(
            lockout.check("john@example.com", "127.0.0.1").is_ok(),
            "another email is a different key"
        );

        lockout.clear("jane@example.com", "127.0.0.1");
        assert!(lockout.check("jane@example.com", "127.0.0.1").is_ok());
    }
}
