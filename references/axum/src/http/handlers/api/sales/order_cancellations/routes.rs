use axum::Router;
use axum::routing::post;

use super::handlers;
use crate::AppState;

/// Registered by `http::registry` inside the `/api` group; the handler requires a
/// bearer token through its `Authenticated` extractor.
pub fn routes() -> Router<AppState> {
    Router::new().route("/orders/{order}/cancellation", post(handlers::store))
}
