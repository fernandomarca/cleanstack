//! The Axum foundation (ADR 0008, phase 1): configuration, the SeaORM connection, a health
//! endpoint and the OpenAPI documentation. The bounded contexts arrive in phase 2; until then
//! this crate is the edge they will plug into, and nothing here depends on a context.

pub mod config;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use sea_orm::{Database, DatabaseConnection};
use serde::Serialize;
use utoipa::{OpenApi, ToSchema};
use utoipa_swagger_ui::SwaggerUi;

use crate::config::Config;

/// What every handler may reach. Contexts add their use cases here as they are generated.
#[derive(Clone)]
pub struct AppState {
    /// The SeaORM connection, when `DATABASE_URL` is configured and reachable at startup.
    pub db: Option<DatabaseConnection>,
}

impl AppState {
    /// Connects to the database when one is configured. A configured but unreachable database
    /// is reported, not fatal: the health endpoint says so, which is what an operator needs.
    pub async fn connect(config: &Config) -> Self {
        let db = match &config.database_url {
            None => None,
            Some(url) => match Database::connect(url).await {
                Ok(db) => Some(db),
                Err(error) => {
                    tracing::warn!(%error, "DATABASE_URL is set but the database is unreachable");
                    None
                }
            },
        };
        Self { db }
    }
}

/// The whole HTTP edge: `/api` routes and the documentation at `/docs`.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .merge(SwaggerUi::new("/docs").url("/api/openapi.json", ApiDoc::openapi()))
        .with_state(state)
}

#[derive(OpenApi)]
#[openapi(
    paths(health),
    components(schemas(Health)),
    info(title = "Axum Clean API", version = "0.1.0")
)]
struct ApiDoc;

/// Whether the application and its database answer.
#[derive(Serialize, ToSchema)]
struct Health {
    /// Always `ok` when the application answers at all.
    status: &'static str,
    /// `connected`, `unavailable` or `not configured`.
    database: &'static str,
}

#[utoipa::path(
    get,
    path = "/api/health",
    operation_id = "health.show",
    tag = "health",
    responses((status = 200, description = "The application answers", body = Health))
)]
async fn health(State(state): State<AppState>) -> Json<Health> {
    let database = match &state.db {
        None => "not configured",
        Some(db) => match db.ping().await {
            Ok(()) => "connected",
            Err(_) => "unavailable",
        },
    };
    Json(Health { status: "ok", database })
}
