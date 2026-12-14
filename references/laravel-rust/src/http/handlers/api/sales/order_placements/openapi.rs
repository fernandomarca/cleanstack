use super::handlers;

/// Merged by `http::registry` into `openapi::document()`.
#[derive(utoipa::OpenApi)]
#[openapi(paths(handlers::store))]
pub struct Api;
