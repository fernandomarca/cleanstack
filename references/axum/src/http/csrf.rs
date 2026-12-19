//! The CSRF token of a web session (ADR 0008 phase 3), mirroring Laravel: one
//! random token per session, kept server-side in the session record and handed
//! to the browser in the `XSRF-TOKEN` cookie — deliberately not `HttpOnly`, so
//! JavaScript can read it and echo the raw value back in the `X-XSRF-TOKEN` (or
//! `X-CSRF-TOKEN`) header of unsafe requests, which the verification middleware
//! (`http::middleware::csrf`) checks against the session's token before the
//! handler runs. The token is issued to the guest
//! session by the safe `GET /login`, stays stable while that session lives,
//! rotates when signing in (the pre-login token must never verify the
//! authenticated session), and dies with the session at logout, whose answer
//! clears the cookie.

use axum::http::HeaderMap;
use rand::distr::{Alphanumeric, SampleString};
use tower_sessions::Session;

use crate::config::Config;
use crate::http::errors::HttpError;

/// The cookie carrying the token to the browser, named as Laravel names it.
pub const CSRF_COOKIE: &str = "XSRF-TOKEN";

/// The session key the token is stored under.
pub const CSRF_TOKEN_KEY: &str = "csrf_token";

/// The headers an unsafe request may echo the token back in, as Laravel
/// accepts them: `X-XSRF-TOKEN` from the cookie (axios sends it) and
/// `X-CSRF-TOKEN` from the page's meta tag.
pub const CSRF_HEADERS: [&str; 2] = ["x-xsrf-token", "x-csrf-token"];

/// The session's token, minting and storing one when the session has none yet:
/// a guest session starts here, an existing session keeps the token its page
/// already holds.
pub async fn token(session: &Session) -> Result<String, HttpError> {
    let existing = session
        .get::<String>(CSRF_TOKEN_KEY)
        .await
        .map_err(HttpError::internal)?;
    match existing {
        Some(token) if !token.is_empty() => Ok(token),
        _ => rotate(session).await,
    }
}

/// A fresh token for the session, replacing whatever it held: signing in
/// rotates, so a token issued to the guest session verifies nothing after.
pub async fn rotate(session: &Session) -> Result<String, HttpError> {
    let token = Alphanumeric.sample_string(&mut rand::rng(), 64);
    session
        .insert(CSRF_TOKEN_KEY, &token)
        .await
        .map_err(HttpError::internal)?;
    Ok(token)
}

/// Whether the request's headers carry the session's token: either accepted
/// header, equal to the token stored server-side. A session holding no token
/// (never issued one, or flushed at logout) verifies nothing, whatever the
/// headers claim.
pub async fn verify(session: &Session, headers: &HeaderMap) -> Result<bool, HttpError> {
    let stored = session
        .get::<String>(CSRF_TOKEN_KEY)
        .await
        .map_err(HttpError::internal)?;
    let Some(stored) = stored.filter(|token| !token.is_empty()) else {
        return Ok(false);
    };
    Ok(CSRF_HEADERS.iter().any(|name| {
        headers
            .get(*name)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|provided| matches(provided, &stored))
    }))
}

/// Token equality in constant time: every byte is compared and the length
/// difference folded in, so how much of a guess was right leaks nothing
/// through timing.
fn matches(provided: &str, expected: &str) -> bool {
    let (provided, expected) = (provided.as_bytes(), expected.as_bytes());
    let mut difference = provided.len() ^ expected.len();
    for index in 0..provided.len().max(expected.len()) {
        let provided_byte = provided.get(index).copied().unwrap_or_default();
        let expected_byte = expected.get(index).copied().unwrap_or_default();
        difference |= usize::from(provided_byte ^ expected_byte);
    }
    difference == 0
}

/// The `Set-Cookie` value issuing `token`: readable by JavaScript (no
/// `HttpOnly`, unlike the session cookie), `SameSite=Lax` and `Path=/` as the
/// session cookie's, and `Secure` wherever the session cookie is.
pub fn cookie(config: &Config, token: &str) -> String {
    let secure = if config.secure_cookies() { "; Secure" } else { "" };
    format!("{CSRF_COOKIE}={token}; Path=/; SameSite=Lax{secure}")
}

/// The `Set-Cookie` value clearing the token cookie at logout, when the
/// session — and with it the token — is gone.
pub fn cleared_cookie(config: &Config) -> String {
    let secure = if config.secure_cookies() { "; Secure" } else { "" };
    format!("{CSRF_COOKIE}=; Path=/; Max-Age=0; SameSite=Lax{secure}")
}

#[cfg(test)]
mod tests {
    use super::{cleared_cookie, cookie, matches};
    use crate::config::Config;

    fn config_in_env(env: &str) -> Config {
        Config {
            env: env.to_owned(),
            ..Config::default()
        }
    }

    #[test]
    fn the_cookie_is_js_readable_and_secure_only_outside_local_and_testing() {
        let testing = cookie(&config_in_env("testing"), "the-token");
        assert_eq!(testing, "XSRF-TOKEN=the-token; Path=/; SameSite=Lax");

        let production = cookie(&config_in_env("production"), "the-token");
        assert_eq!(production, "XSRF-TOKEN=the-token; Path=/; SameSite=Lax; Secure");
    }

    #[test]
    fn only_the_exact_token_matches() {
        assert!(matches("the-token", "the-token"));
        assert!(!matches("the-tokem", "the-token"));
        assert!(!matches("the-token-plus", "the-token"));
        assert!(!matches("the-toke", "the-token"));
        assert!(!matches("", "the-token"));
    }

    #[test]
    fn the_cleared_cookie_empties_and_expires_it() {
        let cleared = cleared_cookie(&config_in_env("testing"));
        assert_eq!(cleared, "XSRF-TOKEN=; Path=/; Max-Age=0; SameSite=Lax");
    }
}
