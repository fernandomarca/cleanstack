pub mod actor;
// cleanstack:web:start
pub mod assets;
pub mod csrf;
// cleanstack:web:end
pub mod errors;
pub mod guards;
pub mod handlers;
// cleanstack:web:start
pub mod inertia;
// cleanstack:web:end
pub mod middleware;
pub mod openapi;
pub mod pagination;
pub mod registry;
// cleanstack:web:start
pub mod sessions;
// cleanstack:web:end
pub mod validation;

use axum::extract::{FromRequestParts, Path};
use axum::http::StatusCode;
use axum::http::request::Parts;
use uuid::Uuid;

use errors::HttpError;

/// The id of the resource a route names (`/api/users/{user}`), parsed as a UUID. An id
/// that is not a UUID names nothing that could exist, so it is the same `404` a missing
/// resource gets, with the same stable code.
pub struct ResourceId(pub Uuid);

impl FromRequestParts<crate::AppState> for ResourceId {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, state: &crate::AppState) -> Result<Self, Self::Rejection> {
        let Path(raw) = Path::<String>::from_request_parts(parts, state)
            .await
            .map_err(|_| not_found())?;
        raw.parse().map(Self).map_err(|_| not_found())
    }
}

fn not_found() -> HttpError {
    HttpError::Coded {
        status: StatusCode::NOT_FOUND,
        code: "not_found",
        message: "The resource was not found.".to_owned(),
    }
}
