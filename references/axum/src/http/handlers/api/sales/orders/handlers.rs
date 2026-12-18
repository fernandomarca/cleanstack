use application::sales::{CreateOrderCommand, GetOrderQuery, ListOrdersQuery, OrderOutput, OrderSummary};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use utoipa::ToSchema;
use validator::{Validate, ValidationError};

use crate::AppState;
use crate::http::ResourceId;
use crate::http::actor::Authenticated;
use crate::http::errors::{HttpError, OrHttp};
use crate::http::openapi::{CodedErrorResponse, ErrorResponse, PaginatedResponse, ValidationErrorResponse};
use crate::http::pagination::current_page;
use crate::http::validation::{Input, Validated, ValidatedQuery, one_of, trim};
use crate::use_cases;

const PER_PAGE: u64 = 15;

/// A new, empty order.
#[derive(Deserialize, Validate, ToSchema)]
pub struct NewOrder {
    /// `BRL`, `EUR` or `USD`.
    #[validate(required, custom(function = "currency_is_known"))]
    #[schema(value_type = String, required = true)]
    pub currency: Option<String>,
}

impl Input for NewOrder {
    fn prepare(&mut self) {
        trim(&mut self.currency);
        if let Some(currency) = &mut self.currency {
            *currency = currency.to_uppercase();
        }
    }
}

#[derive(Deserialize, Validate)]
pub struct OrderFilters {
    #[validate(skip)]
    pub page: Option<String>,
}

impl Input for OrderFilters {}

/// List orders
///
/// Newest first. Customers see their own orders; admins see every order.
#[utoipa::path(
    get,
    path = "/api/orders",
    operation_id = "orders.index",
    tag = "orders",
    security(("bearer" = [])),
    params(("page" = Option<u64>, Query, description = "Page number, from 1")),
    responses(
        (status = 200, description = "One page of orders", body = PaginatedResponse<OrderSummary>),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn index(
    State(state): State<AppState>,
    authenticated: Authenticated,
    ValidatedQuery(filters): ValidatedQuery<OrderFilters>,
) -> Result<Json<PaginatedResponse<OrderSummary>>, HttpError> {
    let db = state.require_db()?;
    let page = use_cases::sales::list_orders(db)
        .execute(
            authenticated.actor(),
            ListOrdersQuery {
                page: current_page(filters.page.as_deref()),
                per_page: PER_PAGE,
            },
        )
        .await
        .or_http()?;

    Ok(Json(PaginatedResponse::new(page, "/api/orders", &[])))
}

/// Draft an order
#[utoipa::path(
    post,
    path = "/api/orders",
    operation_id = "orders.store",
    tag = "orders",
    security(("bearer" = [])),
    request_body = NewOrder,
    responses(
        (status = 201, description = "Draft created, at version 1", body = OrderOutput),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 422, description = "Unsupported currency", body = ValidationErrorResponse),
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn store(
    State(state): State<AppState>,
    authenticated: Authenticated,
    Validated(input): Validated<NewOrder>,
) -> Result<(StatusCode, Json<OrderOutput>), HttpError> {
    let db = state.require_db()?;
    let order = use_cases::sales::create_order(db)
        .execute(
            authenticated.actor(),
            CreateOrderCommand {
                currency: input.currency.expect("validated as required"),
            },
        )
        .await
        .or_http()?;

    Ok((StatusCode::CREATED, Json(order)))
}

/// Show an order
#[utoipa::path(
    get,
    path = "/api/orders/{order}",
    operation_id = "orders.show",
    tag = "orders",
    security(("bearer" = [])),
    params(("order" = Uuid, Path, description = "The order's id")),
    responses(
        (status = 200, description = "The order with its lines", body = OrderOutput),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 404, description = "No such order, or someone else's (`not_found`)", body = CodedErrorResponse),
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn show(
    State(state): State<AppState>,
    authenticated: Authenticated,
    ResourceId(id): ResourceId,
) -> Result<Json<OrderOutput>, HttpError> {
    let db = state.require_db()?;
    let order = use_cases::sales::get_order(db)
        .execute(authenticated.actor(), GetOrderQuery { order_id: id })
        .await
        .or_http()?;

    Ok(Json(order))
}

fn currency_is_known(currency: &str) -> Result<(), ValidationError> {
    one_of(currency, &["BRL", "EUR", "USD"])
}
