//! Who is calling: the bearer token — or, in a full-stack project, the session
//! cookie — resolved to the use cases' `Actor`, as the reference's authenticated
//! guard resolves either.
//! Authorization itself stays in the use cases; this only establishes identity.

use application::Actor;
use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
// cleanstack:web:start
use axum::http::header::LOCATION;
// cleanstack:web:end
use axum::http::HeaderMap;
use axum::http::request::Parts;
// cleanstack:web:start
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
// cleanstack:web:end
use infrastructure::identity::{SeaOrmApiTokens, UserModel};
// cleanstack:web:start
use tower_sessions::Session;
use uuid::Uuid;
// cleanstack:web:end

use super::errors::HttpError;
use super::guards::ApiTokens;
// cleanstack:web:start
use super::sessions::USER_ID_KEY;
// cleanstack:web:end
use crate::AppState;

/// The signed-in user, from the `Authorization: Bearer <token>` header or, in a
/// full-stack project without one, from the session cookie `POST /login` set (an
/// API-only project has no sessions: the bearer token is the only credential). A
/// handler that takes one requires a valid credential either way: missing,
/// malformed or unknown tokens and absent, bogus or ended sessions are the
/// reference's `401`, a session whose user was removed no longer authenticates,
/// and without a configured database the answer is `503`, since no credential can
/// be resolved at all. A bearer token, when presented, is the credential that
/// decides; the session is not consulted behind a bad token.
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

        // cleanstack:web:start api=actor
        let user = match bearer_token(&parts.headers) {
            Some(token) => users
                .user_by_token_hash(&ApiTokens::hash(token))
                .await
                .map_err(HttpError::internal)?,
            None => {
                let session = Session::from_request_parts(parts, state)
                    .await
                    .map_err(|_| HttpError::unauthenticated())?;
                session_user(state, &session).await?
            }
        };
        // cleanstack:web:end

        user.map(|user| Self(actor(&user)))
            .ok_or_else(HttpError::unauthenticated)
    }
}

// cleanstack:web:start
/// The user a session cookie signs in, when it signs anyone in: no stored
/// user id is a guest, a removed user's session resolves to a guest too,
/// and a stored id with no database to resolve it against is the `503`.
/// The web pages read their shared `auth.user` from here.
pub async fn session_user(state: &AppState, session: &Session) -> Result<Option<UserModel>, HttpError> {
    let user_id: Option<Uuid> = session.get(USER_ID_KEY).await.map_err(HttpError::internal)?;
    match user_id {
        Some(user_id) => {
            let db = state.require_db()?;
            SeaOrmApiTokens::new(db.clone())
                .user_by_id(user_id)
                .await
                .map_err(HttpError::internal)
        }
        None => Ok(None),
    }
}

/// The signed-in user a web page requires, from the session cookie alone —
/// a bearer token does not open the web pages, as the reference's web guard
/// is the session one. A guest is redirected to the login page instead of
/// answered `401`: `302` for a visit, `303` for a mutation, so the client
/// lands on the form with a `GET` either way. Without a database, or an
/// `APP_KEY` outside `local` and `testing`, the answer is the session
/// endpoints' `503`, since no session could have been opened.
pub struct SessionUser(pub UserModel);

impl FromRequestParts<AppState> for SessionUser {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        if let Err(error) = state.require_db() {
            return Err(error.into_response());
        }
        if !state.config.sessions_configured() {
            return Err(HttpError::app_key_unavailable().into_response());
        }
        let session = Session::from_request_parts(parts, state)
            .await
            .map_err(|_| redirect_to_login(&parts.method))?;
        match session_user(state, &session).await {
            Ok(Some(user)) => Ok(Self(user)),
            Ok(None) => Err(redirect_to_login(&parts.method)),
            Err(error) => Err(error.into_response()),
        }
    }
}

fn redirect_to_login(method: &Method) -> Response {
    let status = if matches!(*method, Method::GET | Method::HEAD) {
        StatusCode::FOUND
    } else {
        StatusCode::SEE_OTHER
    };
    (status, [(LOCATION.as_str(), "/login")]).into_response()
}

// cleanstack:web:end

/// The user a bearer token signs in, when it signs anyone in: no token, or
/// an unknown one, is a guest, and no database to resolve it against is
/// the `503`. The session cookie is never consulted — the API WebSocket
/// endpoint authenticates by bearer alone, in a full-stack project too.
pub(crate) async fn bearer_user(state: &AppState, headers: &HeaderMap) -> Result<Option<UserModel>, HttpError> {
    let db = state.require_db()?;
    let Some(token) = bearer_token(headers) else {
        return Ok(None);
    };
    SeaOrmApiTokens::new(db.clone())
        .user_by_token_hash(&ApiTokens::hash(token))
        .await
        .map_err(HttpError::internal)
}

/// The use cases' view of a stored user.
pub fn actor(user: &UserModel) -> Actor {
    Actor {
        id: user.id,
        is_admin: user.is_admin(),
    }
}

/// The bearer token a request presents, when it presents one: a `Bearer`
/// scheme with a non-empty token. Anything else — no header, another scheme,
/// an empty token — presents none, and the session cookie decides instead.
/// The Sanctum CSRF check (`http::middleware::csrf`) reads the same rule, so
/// the requests it exempts are exactly the ones the bearer authenticates.
pub(crate) fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let header = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = header.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}
