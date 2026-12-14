use domain::sales::{CustomerId, OrderEvent};
use serde::Serialize;
use uuid::Uuid;

use super::ports::OrderRepository;
use crate::ports::{Clock, EventPublisher, UnitOfWork};
use crate::{Actor, ApplicationError};

pub struct CancelCustomerDraftsCommand {
    pub customer_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CancelCustomerDraftsOutput {
    /// The drafts cancelled by this run; empty when there were none left.
    pub cancelled: Vec<Uuid>,
}

/// Cancels every draft a customer left behind, such as when their account is removed. Placed
/// orders stay: they already belong to the business. Running it twice cancels nothing new.
pub struct CancelCustomerDrafts<R, C, P, U> {
    orders: R,
    clock: C,
    events: P,
    transaction: U,
}

impl<R: OrderRepository, C: Clock, P: EventPublisher<OrderEvent>, U: UnitOfWork> CancelCustomerDrafts<R, C, P, U> {
    pub fn new(orders: R, clock: C, events: P, transaction: U) -> Self {
        Self {
            orders,
            clock,
            events,
            transaction,
        }
    }

    /// Only admins, including `Actor::system()`, cancel someone else's drafts.
    #[tracing::instrument(name = "sales.cancel_customer_drafts", skip_all, fields(actor = %actor.id, customer = %command.customer_id), err(Display))]
    pub async fn execute(
        &self,
        actor: &Actor,
        command: CancelCustomerDraftsCommand,
    ) -> Result<CancelCustomerDraftsOutput, ApplicationError> {
        actor.require_admin()?;

        self.transaction
            .run(Box::pin(async move {
                let mut cancelled = Vec::new();

                for mut order in self.orders.drafts_of(CustomerId::new(command.customer_id)).await? {
                    order.cancel(self.clock.now())?;
                    self.orders.save(&order).await?;
                    self.events.publish(order.pull_events()).await?;
                    cancelled.push(order.id().value());
                }

                Ok(CancelCustomerDraftsOutput { cancelled })
            }))
            .await
    }
}
