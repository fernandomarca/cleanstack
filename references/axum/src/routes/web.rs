use axum::Router;
use axum::middleware::{from_fn, from_fn_with_state};
use axum::routing::{get, post, put};

use crate::AppState;
use crate::http::handlers::{sessions, users, welcome};
use crate::http::{inertia, middleware};

/// The web routes, outside `/api` as in the Laravel for Rust reference: the
/// welcome page, signing in and out by cookie beside the bearer tokens
/// under `/api`, and the user pages the signed-in session reaches. The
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
        .route("/users", get(users::index).post(users::store))
        .route("/users/create", get(users::create))
        .route("/users/{user}/edit", get(users::edit))
        .route("/users/{user}", put(users::update).delete(users::destroy))
        .route_layer(from_fn_with_state(state.clone(), middleware::csrf))
        .route_layer(from_fn(inertia::version_check))
        .route_layer(from_fn_with_state(state.clone(), inertia::web_errors))
}
