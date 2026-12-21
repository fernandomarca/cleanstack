use axum::Router;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};

use crate::AppState;
use crate::http::handlers::{api, health};
use crate::http::{middleware, registry};

/// The `/api` group: the edge's own routes (health, version, tokens), then every
/// unit's routes from the registry. Issuing a token is the one unauthenticated write;
/// the unit handlers and token revocation require a bearer token or the session
/// cookie, and a mutation the cookie authenticates must echo the session's CSRF
/// token, Sanctum-style (`http::middleware::csrf`), while a bearer request stays
/// exempt.
pub fn routes(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/health", get(health::show))
        .route("/version", get(api::version::show))
        .route("/tokens", post(api::tokens::store).delete(api::tokens::destroy))
        .merge(registry::api_routes())
        .route_layer(from_fn_with_state(state.clone(), middleware::api_csrf))
}

/// The edge's own operations, as `(method, path)`, for the completeness test beside
/// the registry's `API_ROUTES`.
pub const EDGE_ROUTES: &[(&str, &str)] = &[
    ("get", "/api/health"),
    ("get", "/api/version"),
    ("post", "/api/tokens"),
    ("delete", "/api/tokens"),
];
