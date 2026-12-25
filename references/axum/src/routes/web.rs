use axum::Router;
use axum::middleware::{from_fn, from_fn_with_state};
use axum::routing::{get, post};

use crate::AppState;
use crate::http::handlers::{broadcasting, sessions, welcome};
use crate::http::{inertia, middleware, registry};

/// The web routes, outside `/api` as in the Laravel for Rust reference: the
/// welcome page, signing in and out by cookie beside the bearer tokens
/// under `/api`, the realtime WebSocket the session cookie authenticates,
/// and the page units the signed-in session reaches, merged
/// from the registry `cleanstack sync` writes from `handlers/web/`. The
/// safe `GET /login` renders the login page and issues the session's CSRF
/// token; the posts sign in (and rotate it) and out (and clear it). Every
/// route here sits behind the CSRF verification middleware, as Laravel's
/// web group does: unsafe methods must echo the session's token or answer
/// `419` without running the handler. The Inertia version check rides
/// along too, answering a stale asset version's `GET` with `409`, and the
/// web error rendering turns a validation failure into the redirect back
/// with the `errors` prop and a `403`/`404`/`500` into the `Error` page.
pub fn routes(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/", get(welcome::show))
        .route("/login", get(sessions::create).post(sessions::store))
        .route("/logout", post(sessions::destroy))
        .route("/broadcasting/ws", get(broadcasting::web))
        .merge(registry::web_routes())
        .route_layer(from_fn_with_state(state.clone(), middleware::csrf))
        .route_layer(from_fn(inertia::version_check))
        .route_layer(from_fn_with_state(state.clone(), inertia::web_errors))
}
