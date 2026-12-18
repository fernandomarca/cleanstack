//! Session login and logout, the JSON counterpart of the Laravel for Rust
//! reference's web session routes (`POST /login`, `POST /logout`): valid
//! credentials open a server-side session in Redis (see `http::sessions`) and the
//! answer carries its signed, `HttpOnly` cookie; logout flushes the session, which
//! deletes the record and clears the cookie. Failures mirror `POST /api/tokens`
//! exactly — the same `422` field errors, the same message whether the email exists
//! or not, the same five-failures-per-minute lockout by email and IP (counted
//! separately, as the reference keys its login limiter apart) — and the same `503`
//! while no database is configured. Without an `APP_KEY` outside `local` and
//! `testing` both answer `503` (`app_key_unavailable`): no session is ever signed
//! with a weak or ephemeral key in production.

use application::identity::ports::PasswordHasher;
use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use domain::identity::PasswordHash;
use infrastructure::identity::{Argon2PasswordHasher, SeaOrmApiTokens};
use serde::Deserialize;
use serde_json::json;
use tower_sessions::Session;
use validator::Validate;

use crate::AppState;
use crate::http::errors::HttpError;
use crate::http::handlers::api::tokens::PeerIp;
use crate::http::sessions::USER_ID_KEY;
use crate::http::validation::{Input, Validated, trim};

/// The credentials to sign in with.
#[derive(Deserialize, Validate)]
pub struct Login {
    #[validate(required, email)]
    pub email: Option<String>,
    #[validate(required)]
    pub password: Option<String>,
}

impl Input for Login {
    fn prepare(&mut self) {
        trim(&mut self.email);
        if let Some(email) = &mut self.email {
            *email = email.to_lowercase();
        }
    }
}

/// Sign in: opens a session and answers with its cookie.
pub async fn store(
    State(state): State<AppState>,
    PeerIp(ip): PeerIp,
    session: Session,
    Validated(input): Validated<Login>,
) -> Result<Response, HttpError> {
    let db = state.require_db()?;
    if !state.config.sessions_configured() {
        return Err(HttpError::app_key_unavailable());
    }
    let email = input.email.expect("validated as required");
    let password = input.password.expect("validated as required");

    if let Err(retry_after) = state.login_lockout.check(&email, &ip) {
        return Ok((
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, retry_after.as_secs().max(1).to_string())],
            Json(json!({ "message": "Too Many Attempts." })),
        )
            .into_response());
    }

    let user = SeaOrmApiTokens::new(db.clone())
        .user_by_email(&email)
        .await
        .map_err(HttpError::internal)?;
    let Some(user) = user else {
        // Hash anyway so a missing account takes as long as a wrong password.
        let _ = Argon2PasswordHasher.hash(&password).await;
        state.login_lockout.hit(&email, &ip);
        return Err(invalid_credentials());
    };
    if !Argon2PasswordHasher
        .check(&password, &PasswordHash::new(user.password.clone()))
        .await
    {
        state.login_lockout.hit(&email, &ip);
        return Err(invalid_credentials());
    }

    state.login_lockout.clear(&email, &ip);
    // A fresh session id at sign-in, as the reference regenerates it: whatever id
    // the caller arrived with never becomes the authenticated one.
    session.cycle_id().await.map_err(HttpError::internal)?;
    session
        .insert(USER_ID_KEY, user.id)
        .await
        .map_err(HttpError::internal)?;

    Ok(Json(json!({ "message": "Authenticated." })).into_response())
}

/// Sign out: ends the session in the store and clears its cookie. Idempotent —
/// signing out with no session is the same answer, as the reference's redirect is.
pub async fn destroy(State(state): State<AppState>, session: Session) -> Result<Response, HttpError> {
    state.require_db()?;
    if !state.config.sessions_configured() {
        return Err(HttpError::app_key_unavailable());
    }
    session.flush().await.map_err(HttpError::internal)?;

    Ok(Json(json!({ "message": "Logged out." })).into_response())
}

fn invalid_credentials() -> HttpError {
    HttpError::invalid("email", "These credentials do not match our records.")
}
