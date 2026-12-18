use axum::Router;
use axum::routing::get;

use super::handlers;
use crate::AppState;

/// Registered by `http::registry` inside the `/api` group; every handler requires a
/// bearer token through its `Authenticated` extractor.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/users", get(handlers::index).post(handlers::store))
        .route(
            "/users/{user}",
            get(handlers::show).put(handlers::update).delete(handlers::destroy),
        )
}
