use axum::Router;
use axum::routing::{get, post};

use crate::AppState;
use crate::http::handlers::{api, health};
use crate::http::registry;

/// The `/api` group: the edge's own routes (health, version, tokens), then every
/// unit's routes from the registry. Issuing a token is the one unauthenticated write;
/// the unit handlers and token revocation require a bearer token.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/health", get(health::show))
        .route("/version", get(api::version::show))
        .route("/tokens", post(api::tokens::store).delete(api::tokens::destroy))
        .merge(registry::api_routes())
}

/// The edge's own operations, as `(method, path)`, for the completeness test beside
/// the registry's `API_ROUTES`.
pub const EDGE_ROUTES: &[(&str, &str)] = &[
    ("get", "/api/health"),
    ("get", "/api/version"),
    ("post", "/api/tokens"),
    ("delete", "/api/tokens"),
];
