use axum::Router;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};

use crate::AppState;
use crate::http::handlers::sessions;
use crate::http::middleware;

/// The web session routes, outside `/api` as in the Laravel for Rust reference:
/// signing in and out by cookie, beside the bearer tokens under `/api`. The
/// safe `GET /login` issues the session's CSRF token; the posts sign in (and
/// rotate it) and out (and clear it). Every route here sits behind the CSRF
/// verification middleware, as Laravel's web group does: unsafe methods must
/// echo the session's token or answer `419` without running the handler.
pub fn routes(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/login", get(sessions::create).post(sessions::store))
        .route("/logout", post(sessions::destroy))
        .route_layer(from_fn_with_state(state.clone(), middleware::csrf))
}
