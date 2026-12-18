use domain::sales::{OrderError, OrderEvent, Quantity, Sku};
use uuid::Uuid;

use super::ports::{OrderRepository, PriceList};
use super::{OrderOutput, ensure_version, load_visible};
use crate::ports::{EventPublisher, UnitOfWork};
use crate::{Actor, ApplicationError};

pub struct AddOrderLineCommand {
    pub order_id: Uuid,
    pub sku: String,
    pub quantity: u32,
    pub expected_version: Option<u64>,
}

pub struct AddOrderLine<R, L, P, U> {
    orders: R,
    prices: L,
    events: P,
    transaction: U,
}

impl<R: OrderRepository, L: PriceList, P: EventPublisher<OrderEvent>, U: UnitOfWork> AddOrderLine<R, L, P, U> {
    pub fn new(orders: R, prices: L, events: P, transaction: U) -> Self {
        Self {
            orders,
            prices,
            events,
            transaction,
        }
    }

    /// Only the customer adds lines to their own draft, at the price list's price.
    #[tracing::instrument(name = "sales.add_order_line", skip_all, fields(actor = %actor.id, order = %command.order_id), err(Display))]
    pub async fn execute(&self, actor: &Actor, command: AddOrderLineCommand) -> Result<OrderOutput, ApplicationError> {
        let sku = Sku::parse(&command.sku)?;
        let quantity = Quantity::new(command.quantity)?;

        self.transaction
            .run(Box::pin(async move {
                let mut order = load_visible(&self.orders, actor, command.order_id, false).await?;
                ensure_version(&order, command.expected_version)?;

                let price = self
                    .prices
                    .price_of(&sku, order.currency())
                    .await?
                    .ok_or(OrderError::NotForSale)?;
                order.add_line(sku, quantity, price)?;

                let version = self.orders.save(&order).await?;
                self.events.publish(order.pull_events()).await?;

                Ok(OrderOutput::new(&order, version)?)
            }))
            .await
    }
}
