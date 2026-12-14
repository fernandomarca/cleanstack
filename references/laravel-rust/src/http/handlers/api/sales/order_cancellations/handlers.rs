use application::sales::{CancelOrderCommand, OrderOutput};
use infrastructure::identity::UserModel;
use laravel::prelude::*;
use uuid::Uuid;

use crate::http::actor::actor;
use crate::http::errors::OrHttp;
use crate::http::handlers::api::sales::order_placements::handlers::VersionCheck;
use crate::http::openapi::{CodedErrorResponse, ErrorResponse};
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
    )
)]
pub async fn store(
    Authenticated(user): Authenticated<UserModel>,
    Params(id): Params<Uuid>,
    Valid(input): Valid<VersionCheck>,
) -> laravel::Result<Json<OrderOutput>> {
    let order = use_cases::sales::cancel_order()
        .execute(
            &actor(&user),
            CancelOrderCommand {
                order_id: id,
                expected_version: input.expected_version,
            },
        )
        .await
        .or_http()?;

    Ok(Json(order))
}
