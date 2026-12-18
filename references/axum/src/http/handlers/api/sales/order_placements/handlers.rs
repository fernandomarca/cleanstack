use application::sales::{OrderOutput, PlaceOrderCommand};
use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use utoipa::ToSchema;
use validator::Validate;

use crate::AppState;
use crate::http::ResourceId;
use crate::http::actor::Authenticated;
use crate::http::errors::{HttpError, OrHttp};
use crate::http::openapi::{CodedErrorResponse, ErrorResponse, ValidationErrorResponse};
use crate::http::validation::{Input, Validated};
use crate::use_cases;

/// Optimistic concurrency check for a state change. Send `{}` to skip it.
#[derive(Deserialize, Validate, ToSchema)]
pub struct VersionCheck {
    /// The order version the client last saw; omit to skip the check.
    #[validate(skip)]
    pub expected_version: Option<u64>,
}

impl Input for VersionCheck {}

/// Place a draft order
#[utoipa::path(
    post,
    path = "/api/orders/{order}/placement",
    operation_id = "order_placements.store",
    tag = "orders",
    security(("bearer" = [])),
    params(("order" = Uuid, Path, description = "The order's id")),
    request_body = VersionCheck,
    responses(
        (status = 200, description = "The placed order", body = OrderOutput),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 404, description = "No such order, or someone else's (`not_found`)", body = CodedErrorResponse),
        (status = 409, description = "Stale version (`conflict.stale_version`), not a draft (`sales.order_not_draft`) or empty (`sales.order_empty`)", body = CodedErrorResponse),
        (status = 422, description = "Invalid `expected_version`", body = ValidationErrorResponse),
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn store(
    State(state): State<AppState>,
    authenticated: Authenticated,
    ResourceId(id): ResourceId,
    Validated(input): Validated<VersionCheck>,
) -> Result<Json<OrderOutput>, HttpError> {
    let db = state.require_db()?;
    let order = use_cases::sales::place_order(db)
        .execute(
            authenticated.actor(),
            PlaceOrderCommand {
                order_id: id,
                expected_version: input.expected_version,
            },
        )
        .await
        .or_http()?;

    Ok(Json(order))
}
