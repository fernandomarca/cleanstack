use application::sales::{CancelOrderCommand, OrderOutput};
use axum::Json;
use axum::extract::State;

use crate::AppState;
use crate::http::ResourceId;
use crate::http::actor::Authenticated;
use crate::http::errors::{HttpError, OrHttp};
use crate::http::handlers::api::sales::order_placements::handlers::VersionCheck;
use crate::http::openapi::{CodedErrorResponse, ErrorResponse, ValidationErrorResponse};
use crate::http::validation::Validated;
use crate::use_cases;

/// Cancel an order
///
/// Customers cancel their own orders; admins cancel any order.
#[utoipa::path(
    post,
    path = "/api/orders/{order}/cancellation",
    operation_id = "order_cancellations.store",
    tag = "orders",
    security(("bearer" = [])),
    params(("order" = Uuid, Path, description = "The order's id")),
    request_body = VersionCheck,
    responses(
        (status = 200, description = "The cancelled order", body = OrderOutput),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 404, description = "No such order, or someone else's (`not_found`)", body = CodedErrorResponse),
        (status = 409, description = "Stale version (`conflict.stale_version`) or already cancelled (`sales.order_already_cancelled`)", body = CodedErrorResponse),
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
    let order = use_cases::sales::cancel_order(db)
        .execute(
            authenticated.actor(),
            CancelOrderCommand {
                order_id: id,
                expected_version: input.expected_version,
            },
        )
        .await
        .or_http()?;

    Ok(Json(order))
}
