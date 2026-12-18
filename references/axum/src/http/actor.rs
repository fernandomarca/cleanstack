//! Who is calling: the bearer token resolved to the use cases' `Actor`, as the
//! reference's authenticated guard resolves it. Authorization itself stays in the use
//! cases; this only establishes identity.

use application::Actor;
use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use infrastructure::identity::{SeaOrmApiTokens, UserModel};

use super::errors::HttpError;
use super::guards::ApiTokens;
use crate::AppState;

/// The signed-in user, from the `Authorization: Bearer <token>` header. A handler that
/// takes one requires a valid token: missing, malformed or unknown tokens are the
/// reference's `401`, and without a configured database the answer is `503`, since no
/// token can be resolved at all.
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
        let token = bearer_token(parts).ok_or_else(HttpError::unauthenticated)?;

        let user = SeaOrmApiTokens::new(db.clone())
            .user_by_token_hash(&ApiTokens::hash(token))
            .await
            .map_err(HttpError::internal)?
            .ok_or_else(HttpError::unauthenticated)?;

        Ok(Self(actor(&user)))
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
