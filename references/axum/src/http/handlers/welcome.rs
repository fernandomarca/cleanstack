//! The welcome page, the counterpart of the reference's `welcome::show`:
//! public, rendered through the Inertia adapter with the framework version
//! the shared page displays.

use axum::extract::State;
use axum::response::Response;
use serde_json::{Map, json};
use tower_sessions::Session;

use crate::AppState;
use crate::http::actor::session_user;
use crate::http::errors::HttpError;
use crate::http::handlers::api::version::AXUM_VERSION;
use crate::http::inertia::Inertia;

pub async fn show(State(state): State<AppState>, session: Session, inertia: Inertia) -> Result<Response, HttpError> {
    let user = session_user(&state, &session).await?;
    let mut props = Map::new();
    props.insert("laravelVersion".to_owned(), json!(AXUM_VERSION));
    inertia.render(&state, user.as_ref(), "Welcome", props).await
}
