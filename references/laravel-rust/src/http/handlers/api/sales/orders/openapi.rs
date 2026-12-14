use application::sales::{OrderLineOutput, OrderOutput, OrderSummary};

use super::handlers;

/// Merged by `http::registry` into `openapi::document()`.
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(handlers::index, handlers::store, handlers::show),
    components(schemas(OrderOutput, OrderLineOutput, OrderSummary)),
    tags((name = "orders", description = "Drafting, filling, placing and cancelling orders (sales context)"))
)]
pub struct Api;
