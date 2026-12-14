use std::sync::Arc;

use laravel::axum::body::Body;
use laravel::prelude::*;
use utoipa_swagger_ui::Config;

/// Serves the Swagger UI files bundled into the binary (`vendored` feature).
pub async fn show(Params(path): Params<String>) -> laravel::Result<http::Response<Body>> {
    let config = Arc::new(Config::from("/docs/openapi.json"));

    let file = utoipa_swagger_ui::serve(&path, config)
        .map_err(|error| laravel::Error::msg(error.to_string()))?
        .ok_or_else(|| laravel::abort(404))?;

    http::Response::builder()
        .header(http::header::CONTENT_TYPE, file.content_type)
        .body(Body::from(file.bytes.into_owned()))
        .map_err(|error| laravel::Error::msg(error.to_string()))
}
