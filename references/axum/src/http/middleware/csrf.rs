//! CSRF verification on the web routes, mirroring Laravel's middleware: an
//! unsafe method (POST, PUT, PATCH, DELETE) must echo the session's token in
//! the `X-XSRF-TOKEN` or `X-CSRF-TOKEN` header (see `http::csrf`), or the
//! request is refused with `419` before the handler runs — a refused login
//! opens no session, a refused logout ends none. Safe methods (GET, HEAD,
//! OPTIONS) are exempt, and the `/api` routes stay outside this layer. The
//! session endpoints' `503` refusals precede the mismatch: with no database,
//! or no `APP_KEY` outside `local` and `testing`, no token could have been
//! issued either, so that is the answer the handlers would have given.

use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tower_sessions::Session;

use crate::AppState;
use crate::http::csrf;
use crate::http::errors::HttpError;

pub async fn csrf(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if matches!(*request.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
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
