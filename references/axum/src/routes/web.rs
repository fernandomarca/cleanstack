use axum::Router;
use axum::routing::{get, post};

use crate::AppState;
use crate::http::handlers::sessions;

/// The web session routes, outside `/api` as in the Laravel for Rust reference:
/// signing in and out by cookie, beside the bearer tokens under `/api`. The
/// safe `GET /login` issues the session's CSRF token; the posts sign in (and
/// rotate it) and out (and clear it).
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/login", get(sessions::create).post(sessions::store))
        .route("/logout", post(sessions::destroy))
}
