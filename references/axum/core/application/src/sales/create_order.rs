use domain::sales::{Currency, CustomerId, Order, OrderEvent, OrderId};

use super::OrderOutput;
use super::ports::OrderRepository;
use crate::ports::{EventPublisher, IdGenerator, UnitOfWork};
use crate::{Actor, ApplicationError};

pub struct CreateOrderCommand {
    /// ISO 4217 code: `BRL`, `EUR` or `USD`.
    pub currency: String,
}

pub struct CreateOrder<R, I, P, U> {
    orders: R,
    ids: I,
    events: P,
    transaction: U,
}

impl<R, I, P, U> CreateOrder<R, I, P, U>
where
    R: OrderRepository,
    I: IdGenerator,
    P: EventPublisher<OrderEvent>,
    U: UnitOfWork,
{
    pub fn new(orders: R, ids: I, events: P, transaction: U) -> Self {
        Self {
            orders,
            ids,
            events,
            transaction,
        }
    }

    /// Drafts an empty order for the actor.
    #[tracing::instrument(name = "sales.create_order", skip_all, fields(actor = %actor.id), err(Display))]
    pub async fn execute(&self, actor: &Actor, command: CreateOrderCommand) -> Result<OrderOutput, ApplicationError> {
        let currency = Currency::parse(&command.currency)?;
        let mut order = Order::draft(OrderId::new(self.ids.next()), CustomerId::new(actor.id), currency);

        self.transaction
            .run(Box::pin(async move {
                let version = self.orders.add(&order).await?;
                self.events.publish(order.pull_events()).await?;

                Ok(OrderOutput::new(&order, version)?)
            }))
            .await
    }
}
