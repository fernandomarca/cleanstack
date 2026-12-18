use domain::sales::OrderEvent;
use uuid::Uuid;

use super::ports::OrderRepository;
use super::{OrderOutput, ensure_version, load_visible};
use crate::ports::{Clock, EventPublisher, UnitOfWork};
use crate::{Actor, ApplicationError};

pub struct PlaceOrderCommand {
    pub order_id: Uuid,
    pub expected_version: Option<u64>,
}

pub struct PlaceOrder<R, C, P, U> {
    orders: R,
    clock: C,
    events: P,
    transaction: U,
}

impl<R: OrderRepository, C: Clock, P: EventPublisher<OrderEvent>, U: UnitOfWork> PlaceOrder<R, C, P, U> {
    pub fn new(orders: R, clock: C, events: P, transaction: U) -> Self {
        Self {
            orders,
            clock,
            events,
            transaction,
        }
    }

    /// Only the customer places their own draft.
    #[tracing::instrument(name = "sales.place_order", skip_all, fields(actor = %actor.id, order = %command.order_id), err(Display))]
    pub async fn execute(&self, actor: &Actor, command: PlaceOrderCommand) -> Result<OrderOutput, ApplicationError> {
        self.transaction
            .run(Box::pin(async move {
                let mut order = load_visible(&self.orders, actor, command.order_id, false).await?;
                ensure_version(&order, command.expected_version)?;

                order.place(self.clock.now())?;

                let version = self.orders.save(&order).await?;
                self.events.publish(order.pull_events()).await?;

                Ok(OrderOutput::new(&order, version)?)
            }))
            .await
    }
}
