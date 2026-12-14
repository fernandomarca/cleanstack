use laravel::prelude::*;

use crate::http::handlers::{api_docs, api_spec};

/// The OpenAPI document of `/api` and its Swagger UI.
pub fn routes(route: &mut Router) {
    route.get("/docs/openapi.json", api_spec::show);
    route.redirect("/docs", "/docs/index.html");
    route.get("/docs/{*path}", api_docs::show);
}
