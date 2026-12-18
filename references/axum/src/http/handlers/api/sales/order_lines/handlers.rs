use application::sales::{AddOrderLineCommand, OrderOutput};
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
use crate::http::validation::{Input, Validated, trim};
use crate::use_cases;

/// A line to add, at the price list's price. A line with the same SKU raises that line's quantity
/// instead.
#[derive(Deserialize, Validate, ToSchema)]
pub struct NewOrderLine {
    /// 1 to 32 letters, digits or dashes; stored uppercase.
    #[validate(required, length(min = 1, max = 32))]
    #[schema(value_type = String, max_length = 32, required = true)]
    pub sku: Option<String>,
    #[validate(required, range(min = 1, max = 999))]
    #[schema(value_type = u32, minimum = 1, maximum = 999, required = true)]
    pub quantity: Option<u32>,
    /// The order version the client last saw; omit to skip the check.
    #[validate(skip)]
    pub expected_version: Option<u64>,
}

impl Input for NewOrderLine {
    fn prepare(&mut self) {
        trim(&mut self.sku);
    }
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
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn store(
    State(state): State<AppState>,
    authenticated: Authenticated,
    ResourceId(id): ResourceId,
    Validated(input): Validated<NewOrderLine>,
) -> Result<Json<OrderOutput>, HttpError> {
    let db = state.require_db()?;
    let order = use_cases::sales::add_order_line(db)
        .execute(
            authenticated.actor(),
            AddOrderLineCommand {
                order_id: id,
                sku: input.sku.expect("validated as required"),
                quantity: input.quantity.expect("validated as required"),
                expected_version: input.expected_version,
            },
        )
        .await
        .or_http()?;

    Ok(Json(order))
}
