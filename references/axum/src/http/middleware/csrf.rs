//! CSRF verification, mirroring Laravel's middleware on the web routes and
//! Sanctum's rule on the `/api`: an unsafe method (POST, PUT, PATCH, DELETE)
//! must echo the session's token in the `X-XSRF-TOKEN` or `X-CSRF-TOKEN`
//! header (see `http::csrf`), or the request is refused with `419` before the
//! handler runs — a refused login opens no session, a refused logout ends
//! none, a refused `/api` mutation writes nothing. Safe methods (GET, HEAD,
//! OPTIONS) are exempt everywhere. On the web routes every unsafe request is
//! checked, and the session endpoints' `503` refusals precede the mismatch:
//! with no database, or no `APP_KEY` outside `local` and `testing`, no token
//! could have been issued either, so that is the answer the handlers would
//! have given. On the `/api` only the requests the session cookie
//! authenticates are checked, because that cookie is ambient authority a
//! cross-site form could ride; a bearer token is not, so presenting one —
//! even beside the cookie, where it is the credential that decides (see
//! `http::actor`) — stays exempt, and a guest or bogus session authenticates
//! nobody, so it keeps the handler's `401` instead of a `419`.

use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tower_sessions::Session;

use crate::AppState;
use crate::http::actor::{bearer_token, session_user};
use crate::http::csrf;
use crate::http::errors::HttpError;

/// The web routes' check: every unsafe method must echo the session's token.
pub async fn csrf(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if is_safe(request.method()) {
        return next.run(request).await;
    }
    if let Err(error) = state.require_db() {
        return error.into_response();
    }
    if !state.config.sessions_configured() {
        return HttpError::app_key_unavailable().into_response();
    }

    // No session in the extensions means no token was ever issued to this
    // caller: the same mismatch as a wrong header.
    let verified = match request.extensions().get::<Session>() {
        Some(session) => csrf::verify(session, request.headers()).await,
        None => Ok(false),
    };
    match verified {
        Ok(true) => next.run(request).await,
        Ok(false) => HttpError::csrf_token_mismatch().into_response(),
        Err(error) => error.into_response(),
    }
}

/// The `/api` check, Sanctum-style: an unsafe method the session cookie
/// authenticates must echo that session's token. Safe methods and bearer
/// requests are exempt, and so is a session that signs nobody in — a guest,
/// a bogus cookie, a removed user's session — whose answer stays the
/// handler's `401` (or, for issuing a token, its unauthenticated write).
pub async fn api_csrf(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if is_safe(request.method()) || bearer_token(request.headers()).is_some() {
        return next.run(request).await;
    }
    let Some(session) = request.extensions().get::<Session>() else {
        return next.run(request).await;
    };
    match session_user(&state, session).await {
        // The cookie authenticates this mutation: the token decides.
        Ok(Some(_user)) => match csrf::verify(session, request.headers()).await {
            Ok(true) => next.run(request).await,
            Ok(false) => HttpError::csrf_token_mismatch().into_response(),
            Err(error) => error.into_response(),
        },
        Ok(None) => next.run(request).await,
        Err(error) => error.into_response(),
    }
}

fn is_safe(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}
