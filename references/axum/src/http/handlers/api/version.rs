use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub struct Version {
    /// The Axum version serving the API.
    axum: &'static str,
}

/// The Axum release this edge is built on; bump it with the `axum` requirement in
/// `Cargo.toml`, the way the reference reports its framework's version.
pub const AXUM_VERSION: &str = "0.8.9";

/// Show the framework version
#[utoipa::path(get, path = "/api/version", operation_id = "version.show", tag = "meta", responses((status = 200, body = Version)))]
pub async fn show() -> Json<Version> {
    Json(Version { axum: AXUM_VERSION })
}
