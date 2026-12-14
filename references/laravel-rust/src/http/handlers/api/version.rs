use laravel::prelude::*;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub struct Version {
    /// The Laravel for Rust version serving the API.
    laravel: &'static str,
}

/// Show the framework version
#[utoipa::path(get, path = "/api/version", operation_id = "version.show", tag = "meta", responses((status = 200, body = Version)))]
pub async fn show() -> Json<Version> {
    Json(Version {
        laravel: laravel::VERSION,
    })
}
