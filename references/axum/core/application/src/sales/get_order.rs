use uuid::Uuid;

use super::ports::OrderRepository;
use super::{OrderOutput, load_visible};
use crate::{Actor, ApplicationError};

pub struct GetOrderQuery {
    pub order_id: Uuid,
}

pub struct GetOrder<R> {
    orders: R,
}

impl<R: OrderRepository> GetOrder<R> {
    pub fn new(orders: R) -> Self {
        Self { orders }
    }

    /// The customer sees their own orders; admins see every order.
    #[tracing::instrument(name = "sales.get_order", skip_all, fields(actor = %actor.id, order = %query.order_id), err(Display))]
    pub async fn execute(&self, actor: &Actor, query: GetOrderQuery) -> Result<OrderOutput, ApplicationError> {
        let order = load_visible(&self.orders, actor, query.order_id, true).await?;
        let version = order.version();

        Ok(OrderOutput::new(&order, version)?)
    }
}
