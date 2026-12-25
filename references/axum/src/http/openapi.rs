//! The OpenAPI document for the `/api` routes, served at `/docs` on a developer's
//! machine (ADR 0006). Every `/api` route must appear in it (`tests/openapi.rs`): the
//! edge's own operations are here, and each resource describes its own in an `Api` next
//! to its handlers (`handlers::api::<context>::<resource>::Api`), merged by
//! `http::registry`.

use std::collections::BTreeMap;

use serde::Serialize;
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi, ToSchema};

use crate::http::handlers::{api, broadcasting, health};

pub use super::pagination::{PaginatedResponse, PaginationLink};

/// The whole `/api` document: the edge's operations, then each resource's (`http::registry`).
pub fn document() -> utoipa::openapi::OpenApi {
    crate::http::registry::merge_api_docs(ApiDoc::openapi())
}

/// The operations that belong to no bounded context: health, the API's version, its tokens and the realtime WebSocket.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Clean Architecture API",
        description = "Bearer tokens come from `POST /api/tokens`.",
        version = "0.1.0"
    ),
    paths(health::show, api::version::show, api::tokens::store, api::tokens::destroy, broadcasting::api),
    modifiers(&BearerToken),
    tags(
        (name = "tokens", description = "Issuing and revoking API tokens"),
        (name = "broadcasting", description = "Realtime broadcasts over a WebSocket")
    )
)]
pub struct ApiDoc;

struct BearerToken;

impl Modify for BearerToken {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        openapi
            .components
            .get_or_insert_with(Default::default)
            .add_security_scheme(
                "bearer",
                SecurityScheme::Http(HttpBuilder::new().scheme(HttpAuthScheme::Bearer).build()),
            );
    }
}

/// The JSON error body, as for `401`, `404` and `429`.
#[derive(Serialize, ToSchema)]
pub struct ErrorResponse {
    pub message: String,
}

/// A use case error that is not about one input field (`403`, `404`, `409`). `code` is stable
/// across releases, such as `identity.cannot_remove_self`; `message` is for humans.
#[derive(Serialize, ToSchema)]
pub struct CodedErrorResponse {
    pub message: String,
    pub code: String,
}

/// The `422 Unprocessable Content` body.
#[derive(Serialize, ToSchema)]
pub struct ValidationErrorResponse {
    pub message: String,
    pub errors: BTreeMap<String, Vec<String>>,
}
