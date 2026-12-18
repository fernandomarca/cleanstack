use axum::Router;
use utoipa_swagger_ui::SwaggerUi;

use crate::http::openapi;

/// The OpenAPI document of `/api` and its Swagger UI, registered only when
/// `APP_ENV=local`, as in an API-only Laravel for Rust project (ADR 0006): production
/// serves no documentation.
pub fn routes() -> Router {
    SwaggerUi::new("/docs")
        .url("/docs/openapi.json", openapi::document())
        .into()
}
