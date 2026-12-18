use std::net::SocketAddr;

use application::identity::ports::PasswordHasher;
use axum::Json;
use axum::extract::{ConnectInfo, FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use domain::identity::PasswordHash;
use infrastructure::identity::{Argon2PasswordHasher, SeaOrmApiTokens};
use rand::distr::{Alphanumeric, SampleString};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

use crate::AppState;
use crate::http::actor::Authenticated;
use crate::http::errors::HttpError;
use crate::http::guards::ApiTokens;
use crate::http::openapi::{CodedErrorResponse, ErrorResponse, ValidationErrorResponse};
use crate::http::validation::{Input, Validated, trim};

/// The credentials to exchange for a token.
#[derive(Deserialize, Validate, ToSchema)]
pub struct NewToken {
    #[validate(required, email)]
    #[schema(value_type = String, format = Email, required = true)]
    pub email: Option<String>,
    #[validate(required)]
    #[schema(value_type = String, format = Password, required = true)]
    pub password: Option<String>,
}

impl Input for NewToken {
    fn prepare(&mut self) {
        trim(&mut self.email);
        if let Some(email) = &mut self.email {
            *email = email.to_lowercase();
        }
    }
}

/// A new API token. It is shown only once: only its hash is stored.
#[derive(Serialize, ToSchema)]
pub struct IssuedToken {
    pub token: String,
}

/// Issue an API token
///
/// Replaces the user's previous token. Five failed attempts per email and IP lock the endpoint for a minute.
#[utoipa::path(
    post,
    path = "/api/tokens",
    operation_id = "tokens.store",
    tag = "tokens",
    request_body = NewToken,
    responses(
        (status = 201, description = "Token issued", body = IssuedToken),
        (status = 422, description = "Invalid credentials", body = ValidationErrorResponse),
        (status = 429, description = "Too many failed attempts", body = ErrorResponse),
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn store(
    State(state): State<AppState>,
    PeerIp(ip): PeerIp,
    Validated(input): Validated<NewToken>,
) -> Result<Response, HttpError> {
    let db = state.require_db()?;
    let email = input.email.expect("validated as required");
    let password = input.password.expect("validated as required");

    if let Err(retry_after) = state.lockout.check(&email, &ip) {
        return Ok((
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, retry_after.as_secs().max(1).to_string())],
            Json(serde_json::json!({ "message": "Too Many Attempts." })),
        )
            .into_response());
    }

    let tokens = SeaOrmApiTokens::new(db.clone());
    let user = tokens.user_by_email(&email).await.map_err(HttpError::internal)?;
    let Some(user) = user else {
        // Hash anyway so a missing account takes as long as a wrong password.
        let _ = Argon2PasswordHasher.hash(&password).await;
        state.lockout.hit(&email, &ip);
        return Err(invalid_credentials());
    };
    if !Argon2PasswordHasher
        .check(&password, &PasswordHash::new(user.password.clone()))
        .await
    {
        state.lockout.hit(&email, &ip);
        return Err(invalid_credentials());
    }

    state.lockout.clear(&email, &ip);
    let token = Alphanumeric.sample_string(&mut rand::rng(), 40);
    tokens
        .set_token_hash(user.id, Some(&ApiTokens::hash(&token)))
        .await
        .map_err(HttpError::internal)?;

    Ok((StatusCode::CREATED, Json(IssuedToken { token })).into_response())
}

/// Revoke the current API token
#[utoipa::path(
    delete,
    path = "/api/tokens",
    operation_id = "tokens.destroy",
    tag = "tokens",
    security(("bearer" = [])),
    responses(
        (status = 204, description = "Token revoked"),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn destroy(State(state): State<AppState>, authenticated: Authenticated) -> Result<StatusCode, HttpError> {
    let db = state.require_db()?;
    SeaOrmApiTokens::new(db.clone())
        .set_token_hash(authenticated.actor().id, None)
        .await
        .map_err(HttpError::internal)?;

    Ok(StatusCode::NO_CONTENT)
}

fn invalid_credentials() -> HttpError {
    HttpError::invalid("email", "These credentials do not match our records.")
}

/// The caller's IP for the lockout key: the peer address the server accepted, never a
/// forwarded header a caller can spoof to dodge the lockout. Without connection info
/// (an in-process test, say) every caller shares the `unknown` key.
pub struct PeerIp(pub String);

impl FromRequestParts<AppState> for PeerIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &AppState) -> Result<Self, Self::Rejection> {
        let ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(addr)| addr.ip().to_string())
            .unwrap_or_else(|| "unknown".to_owned());
        Ok(Self(ip))
    }
}
