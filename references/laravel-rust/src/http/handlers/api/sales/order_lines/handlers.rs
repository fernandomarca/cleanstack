use application::sales::{AddOrderLineCommand, OrderOutput};
use infrastructure::identity::UserModel;
use laravel::prelude::*;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::http::actor::actor;
use crate::http::errors::OrHttp;
use crate::http::openapi::{CodedErrorResponse, ErrorResponse, ValidationErrorResponse};
use crate::use_cases;

/// A line to add, at the price list's price. A line with the same SKU raises that line's quantity
/// instead.
#[laravel::input]
#[validate(authenticated)]
#[derive(ToSchema)]
pub struct NewOrderLine {
    /// 1 to 32 letters, digits or dashes; stored uppercase.
    #[validate(required, max_length(32))]
    pub sku: String,
    #[validate(required, min_value(1), max_value(999))]
    pub quantity: u32,
    /// The order version the client last saw; omit to skip the check.
    pub expected_version: Option<u64>,
}

/// Add a line to a draft order
#[utoipa::path(
    post,
    path = "/api/orders/{order}/lines",
    operation_id = "order_lines.store",
    tag = "orders",
    security(("bearer" = [])),
    params(("order" = Uuid, Path, description = "The order's id")),
    request_body = NewOrderLine,
    responses(
        (status = 200, description = "The order with the new line", body = OrderOutput),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 404, description = "No such order, or someone else's (`not_found`)", body = CodedErrorResponse),
        (status = 409, description = "Stale `expected_version` (`conflict.stale_version`), not a draft (`sales.order_not_draft`) or 20 lines already (`sales.too_many_lines`)", body = CodedErrorResponse),
        (status = 422, description = "Invalid SKU or quantity, or a SKU with no price in the order's currency", body = ValidationErrorResponse),
    )
)]
pub async fn store(
    Authenticated(user): Authenticated<UserModel>,
    Params(id): Params<Uuid>,
    Valid(input): Valid<NewOrderLine>,
) -> laravel::Result<Json<OrderOutput>> {
    let order = use_cases::sales::add_order_line()
        .execute(
            &actor(&user),
            AddOrderLineCommand {
                order_id: id,
                sku: input.sku,
                quantity: input.quantity,
                expected_version: input.expected_version,
            },
        )
        .await
        .or_http()?;

    Ok(Json(order))
}
