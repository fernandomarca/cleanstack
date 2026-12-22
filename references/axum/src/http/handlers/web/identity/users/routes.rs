use axum::Router;
use axum::routing::{get, put};

use super::handlers;
use crate::AppState;

/// Registered by `http::registry` inside the signed-in web group, behind its
/// CSRF, Inertia version and web error layers; guests are redirected to the
/// login page by the handlers' `SessionUser` extractor.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/users", get(handlers::index).post(handlers::store))
        .route("/users/create", get(handlers::create))
        .route("/users/{user}/edit", get(handlers::edit))
        .route("/users/{user}", put(handlers::update).delete(handlers::destroy))
}
