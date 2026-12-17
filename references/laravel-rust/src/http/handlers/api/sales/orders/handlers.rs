use application::sales::{CreateOrderCommand, GetOrderQuery, ListOrdersQuery, OrderOutput, OrderSummary};
use infrastructure::identity::UserModel;
use laravel::http::Created;
use laravel::pagination::{self, Paginator};
use laravel::prelude::*;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::http::actor::actor;
use crate::http::errors::OrHttp;
use crate::http::openapi::{CodedErrorResponse, ErrorResponse, PaginatedResponse, ValidationErrorResponse};
use crate::http::pagination::to_paginator;
use crate::use_cases;

const PER_PAGE: u64 = 15;

/// A new, empty order.
#[laravel::input]
#[validate(authenticated)]
#[derive(ToSchema)]
pub struct NewOrder {
    /// `BRL`, `EUR` or `USD`.
    #[transform(uppercase)]
    #[validate(required, one_of(["BRL", "EUR", "USD"]))]
    pub currency: String,
}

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
    )
)]
pub async fn index(Authenticated(user): Authenticated<UserModel>) -> laravel::Result<Json<Paginator<OrderSummary>>> {
    let page = use_cases::sales::list_orders()
        .execute(
            &actor(&user),
            ListOrdersQuery {
                page: pagination::current_page(),
                per_page: PER_PAGE,
            },
        )
        .await
        .or_http()?;

    Ok(Json(to_paginator(page)))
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
    )
)]
pub async fn store(
    Authenticated(user): Authenticated<UserModel>,
    Valid(input): Valid<NewOrder>,
) -> laravel::Result<Created<OrderOutput>> {
    let order = use_cases::sales::create_order()
        .execute(
            &actor(&user),
            CreateOrderCommand {
                currency: input.currency,
            },
        )
        .await
        .or_http()?;

    Ok(Created(order))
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
    )
)]
pub async fn show(
    Authenticated(user): Authenticated<UserModel>,
    Params(id): Params<Uuid>,
) -> laravel::Result<Json<OrderOutput>> {
    let order = use_cases::sales::get_order()
        .execute(&actor(&user), GetOrderQuery { order_id: id })
        .await
        .or_http()?;

    Ok(Json(order))
}
