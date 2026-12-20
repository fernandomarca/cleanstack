//! Who is calling: the bearer token or the session cookie resolved to the use
//! cases' `Actor`, as the reference's authenticated guard resolves either.
//! Authorization itself stays in the use cases; this only establishes identity.

use application::Actor;
use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use infrastructure::identity::{SeaOrmApiTokens, UserModel};
use tower_sessions::Session;
use uuid::Uuid;

use super::errors::HttpError;
use super::guards::ApiTokens;
use super::sessions::USER_ID_KEY;
use crate::AppState;

/// The signed-in user, from the `Authorization: Bearer <token>` header or, without
/// one, from the session cookie `POST /login` set. A handler that takes one
/// requires a valid credential either way: missing, malformed or unknown tokens
/// and absent, bogus or ended sessions are the reference's `401`, a session whose
/// user was removed no longer authenticates, and without a configured database
/// the answer is `503`, since no credential can be resolved at all. A bearer token,
/// when presented, is the credential that decides; the session is not consulted
/// behind a bad token.
pub struct Authenticated(pub Actor);

impl Authenticated {
    pub fn actor(&self) -> &Actor {
        &self.0
    }
}

impl FromRequestParts<AppState> for Authenticated {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let db = state.db.as_ref().ok_or_else(HttpError::database_unavailable)?;
        let users = SeaOrmApiTokens::new(db.clone());

        let user = match bearer_token(parts) {
            Some(token) => users
                .user_by_token_hash(&ApiTokens::hash(token))
                .await
                .map_err(HttpError::internal)?,
            None => {
                let session = Session::from_request_parts(parts, state)
                    .await
                    .map_err(|_| HttpError::unauthenticated())?;
                let user_id: Option<Uuid> = session.get(USER_ID_KEY).await.map_err(HttpError::internal)?;
                match user_id {
                    Some(user_id) => users.user_by_id(user_id).await.map_err(HttpError::internal)?,
                    None => None,
                }
            }
        };

        user.map(|user| Self(actor(&user)))
            .ok_or_else(HttpError::unauthenticated)
    }
}

/// The use cases' view of a stored user.
pub fn actor(user: &UserModel) -> Actor {
    Actor {
        id: user.id,
        is_admin: user.is_admin(),
    }
}

fn bearer_token(parts: &Parts) -> Option<&str> {
    let header = parts.headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = header.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}
