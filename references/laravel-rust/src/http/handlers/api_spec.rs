use crate::http::openapi;
use laravel::prelude::*;

pub async fn show() -> Json<utoipa::openapi::OpenApi> {
    Json(openapi::document())
}
