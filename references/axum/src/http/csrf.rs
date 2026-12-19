//! The CSRF token of a web session (ADR 0008 phase 3), mirroring Laravel: one
//! random token per session, kept server-side in the session record and handed
//! to the browser in the `XSRF-TOKEN` cookie — deliberately not `HttpOnly`, so
//! JavaScript can read it and echo the raw value back in the `X-XSRF-TOKEN` (or
//! `X-CSRF-TOKEN`) header of unsafe requests. The token is issued to the guest
//! session by the safe `GET /login`, stays stable while that session lives,
//! rotates when signing in (the pre-login token must never verify the
//! authenticated session), and dies with the session at logout, whose answer
//! clears the cookie.

use rand::distr::{Alphanumeric, SampleString};
use tower_sessions::Session;

use crate::config::Config;
use crate::http::errors::HttpError;

/// The cookie carrying the token to the browser, named as Laravel names it.
pub const CSRF_COOKIE: &str = "XSRF-TOKEN";

/// The session key the token is stored under.
pub const CSRF_TOKEN_KEY: &str = "csrf_token";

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
    use super::{cleared_cookie, cookie};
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
    fn the_cleared_cookie_empties_and_expires_it() {
        let cleared = cleared_cookie(&config_in_env("testing"));
        assert_eq!(cleared, "XSRF-TOKEN=; Path=/; Max-Age=0; SameSite=Lax");
    }
}
