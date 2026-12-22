//! Session login and logout, the counterpart of the Laravel for Rust
//! reference's web session routes (`GET /login`, `POST /login`, `POST /logout`):
//! the safe `GET` renders the `Auth/Login` Inertia page, opens (or reuses)
//! the guest session and issues its CSRF token
//! in the JS-readable `XSRF-TOKEN` cookie (see `http::csrf`); valid
//! credentials open a
//! server-side session in Redis (see `http::sessions`), rotate that token, and
//! the answer carries its signed, `HttpOnly` cookie beside the rotated one;
//! logout flushes the session, which deletes the record and clears both
//! cookies. An Inertia visit is redirected as the reference's pages are —
//! sign-in `303` to the users page, sign-out `303` back to the login page,
//! and a failed sign-in back to the form with the `errors` prop (see
//! `http::inertia::web_errors`) — while a visit without the Inertia header
//! keeps the JSON answers. Failures mirror `POST /api/tokens`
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
use serde_json::{Map, json};
use tower_sessions::Session;
use validator::Validate;

use crate::AppState;
use crate::http::actor::session_user;
use crate::http::csrf;
use crate::http::errors::HttpError;
use crate::http::handlers::api::tokens::PeerIp;
use crate::http::inertia::{Inertia, redirect_after_mutation};
use crate::http::sessions::USER_ID_KEY;
use crate::http::validation::{Input, ValidatedForm, trim};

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

/// The login page: renders `Auth/Login` through the Inertia adapter,
/// opens (or reuses) the session and answers with its CSRF token in the
/// `XSRF-TOKEN` cookie, minting one for a fresh guest session and keeping
/// the current one otherwise, so the page that already holds it is never
/// rotated out from under.
pub async fn create(State(state): State<AppState>, session: Session, inertia: Inertia) -> Result<Response, HttpError> {
    state.require_db()?;
    if !state.config.sessions_configured() {
        return Err(HttpError::app_key_unavailable());
    }
    let token = csrf::token(&session).await?;
    let user = session_user(&state, &session).await?;

    let mut response = inertia.render(&state, user.as_ref(), "Auth/Login", Map::new()).await?;
    response.headers_mut().insert(
        header::SET_COOKIE,
        csrf::cookie(&state.config, &token)
            .parse()
            .expect("the CSRF cookie is a header value"),
    );
    Ok(response)
}

/// Sign in: opens a session and answers with its cookie — a `303` to the
/// users page for an Inertia visit, the JSON answer for the rest.
pub async fn store(
    State(state): State<AppState>,
    PeerIp(ip): PeerIp,
    session: Session,
    inertia: Inertia,
    ValidatedForm(input): ValidatedForm<Login>,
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
    // The guest token dies at sign-in, as the reference regenerates it: only
    // the rotated one, handed back in the cookie, verifies from here.
    let token = csrf::rotate(&session).await?;

    let mut response = if inertia.is_inertia() {
        redirect_after_mutation("/users")
    } else {
        Json(json!({ "message": "Authenticated." })).into_response()
    };
    response.headers_mut().insert(
        header::SET_COOKIE,
        csrf::cookie(&state.config, &token)
            .parse()
            .expect("the CSRF cookie is a header value"),
    );
    Ok(response)
}

/// Sign out: ends the session in the store and clears its cookie — a `303`
/// back to the login page for an Inertia visit, the JSON answer for the
/// rest. Idempotent — signing out with no session is the same answer, as
/// the reference's redirect is.
pub async fn destroy(State(state): State<AppState>, session: Session, inertia: Inertia) -> Result<Response, HttpError> {
    state.require_db()?;
    if !state.config.sessions_configured() {
        return Err(HttpError::app_key_unavailable());
    }
    session.flush().await.map_err(HttpError::internal)?;

    // The flushed session takes the token with it; the cookie is cleared so
    // no page keeps echoing a token that verifies nothing.
    let mut response = if inertia.is_inertia() {
        redirect_after_mutation("/login")
    } else {
        Json(json!({ "message": "Logged out." })).into_response()
    };
    response.headers_mut().insert(
        header::SET_COOKIE,
        csrf::cleared_cookie(&state.config)
            .parse()
            .expect("the cleared CSRF cookie is a header value"),
    );
    Ok(response)
}

fn invalid_credentials() -> HttpError {
    HttpError::invalid("email", "These credentials do not match our records.")
}
