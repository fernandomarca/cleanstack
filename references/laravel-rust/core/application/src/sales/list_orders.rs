use domain::sales::CustomerId;
use jiff::Timestamp;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::ports::OrderQueries;
use crate::{Actor, ApplicationError, Page};

pub struct ListOrdersQuery {
    pub page: u64,
    pub per_page: u64,
}

/// An order as listings show it, without its lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct OrderSummary {
    pub id: Uuid,
    pub customer_id: Uuid,
    /// `draft`, `placed` or `cancelled`.
    pub status: String,
    pub currency: String,
    pub total_minor: i64,
    pub line_count: u64,
    pub version: u64,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub placed_at: Option<Timestamp>,
}

pub struct ListOrders<Q> {
    queries: Q,
}

impl<Q: OrderQueries> ListOrders<Q> {
    pub fn new(queries: Q) -> Self {
        Self { queries }
    }

    /// Customers list their own orders; admins list every order.
    #[tracing::instrument(name = "sales.list_orders", skip_all, fields(actor = %actor.id), err(Display))]
    pub async fn execute(&self, actor: &Actor, query: ListOrdersQuery) -> Result<Page<OrderSummary>, ApplicationError> {
        let (page, per_page) = Page::<OrderSummary>::bounds(query.page, query.per_page);
        let customer = (!actor.is_admin).then(|| CustomerId::new(actor.id));

        self.queries.list(customer, page, per_page).await
    }
}
