use application::sales::{OrderOutput, PlaceOrderCommand};
use infrastructure::identity::UserModel;
use laravel::prelude::*;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::http::actor::actor;
use crate::http::errors::OrHttp;
use crate::http::openapi::{CodedErrorResponse, ErrorResponse};
use crate::use_cases;

/// Optimistic concurrency check for a state change. Send `{}` to skip it.
#[laravel::input]
#[validate(authenticated)]
#[derive(ToSchema)]
pub struct VersionCheck {
    /// The order version the client last saw; omit to skip the check.
    pub expected_version: Option<u64>,
}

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
    )
)]
pub async fn store(
    Authenticated(user): Authenticated<UserModel>,
    Params(id): Params<Uuid>,
    Valid(input): Valid<VersionCheck>,
) -> laravel::Result<Json<OrderOutput>> {
    let order = use_cases::sales::place_order()
        .execute(
            &actor(&user),
            PlaceOrderCommand {
                order_id: id,
                expected_version: input.expected_version,
            },
        )
        .await
        .or_http()?;

    Ok(Json(order))
}
