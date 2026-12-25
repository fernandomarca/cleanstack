use axum::Router;
// cleanstack:web:start
use axum::middleware::from_fn_with_state;
// cleanstack:web:end
use axum::routing::{get, post};

use crate::AppState;
use crate::http::handlers::{api, broadcasting, health};
// cleanstack:web:start
use crate::http::middleware;
// cleanstack:web:end
use crate::http::registry;

/// The `/api` group: the edge's own routes (health, version, tokens, the
/// realtime WebSocket), then every
/// unit's routes from the registry. Issuing a token is the one unauthenticated write;
/// the unit handlers and token revocation require a bearer token — or, in a
/// full-stack project, the session cookie, and a mutation the cookie authenticates
/// must echo the session's CSRF token, Sanctum-style (`http::middleware::csrf`),
/// while a bearer request stays exempt. An API-only project has no session cookie:
/// the bearer token is the only credential.
// In an API-only project the Sanctum layer below stays out and `state` goes
// unused; the signature is the same either way.
#[allow(unused_variables)]
pub fn routes(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/health", get(health::show))
        .route("/version", get(api::version::show))
        .route("/tokens", post(api::tokens::store).delete(api::tokens::destroy))
        .route("/broadcasting/ws", get(broadcasting::api))
        .merge(registry::api_routes())
        // cleanstack:web:start
        .route_layer(from_fn_with_state(state.clone(), middleware::api_csrf))
    // cleanstack:web:end
}

/// The edge's own operations, as `(method, path)`, for the completeness test beside
/// the registry's `API_ROUTES`.
pub const EDGE_ROUTES: &[(&str, &str)] = &[
    ("get", "/api/health"),
    ("get", "/api/version"),
    ("post", "/api/tokens"),
    ("delete", "/api/tokens"),
    ("get", "/api/broadcasting/ws"),
];
