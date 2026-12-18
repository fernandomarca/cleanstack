use axum::Router;
use axum::routing::post;

use crate::AppState;
use crate::http::handlers::sessions;

/// The web session routes, outside `/api` as in the Laravel for Rust reference:
/// signing in and out by cookie, beside the bearer tokens under `/api`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/login", post(sessions::store))
        .route("/logout", post(sessions::destroy))
}
