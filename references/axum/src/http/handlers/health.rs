use axum::Json;
use axum::extract::State;
use serde::Serialize;
use utoipa::ToSchema;

use crate::AppState;

/// Whether the application and its database answer.
#[derive(Serialize, ToSchema)]
pub struct Health {
    /// Always `ok` when the application answers at all.
    status: &'static str,
    /// `connected`, `unavailable` or `not configured`.
    database: &'static str,
}

/// Show the application's health
#[utoipa::path(
    get,
    path = "/api/health",
    operation_id = "health.show",
    tag = "health",
    responses((status = 200, description = "The application answers", body = Health))
)]
pub async fn show(State(state): State<AppState>) -> Json<Health> {
    let database = match &state.db {
        None => "not configured",
        Some(db) => match db.ping().await {
            Ok(()) => "connected",
            Err(_) => "unavailable",
        },
    };
    Json(Health { status: "ok", database })
}
