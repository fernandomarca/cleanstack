//! What sales does when other contexts publish events: an anticorruption layer. Sales reads each
//! foreign event with its own small type, takes only the fields it needs, and turns it into one
//! of its own use cases, run by an idempotent queued job.

use application::Actor;
use application::sales::{CancelCustomerDrafts, CancelCustomerDraftsCommand};
use laravel::queue::{Queueable, job};
use serde::Deserialize;
use uuid::Uuid;

use super::{LaravelOrderRepository, OutboxOrderEvents};
use crate::inbox;
use crate::outbox::OutboxMessageModel;
use crate::shared::{LaravelClock, LaravelUnitOfWork, into_laravel};

/// Sales' view of `identity.user_removed` v1: a customer who left.
#[derive(Deserialize)]
struct CustomerLeft {
    #[serde(rename = "user_id")]
    customer_id: Uuid,
}

/// Queues sales' reaction to another context's event; ignores the events sales doesn't follow.
pub(crate) async fn consume(message: &OutboxMessageModel) -> laravel::Result<()> {
    if let ("identity.user_removed", 1) = (message.event_type.as_str(), message.event_version) {
        let event: CustomerLeft = message.read()?;

        CancelDraftsOfDepartedCustomer {
            message_id: message.id,
            customer_id: event.customer_id,
        }
        .dispatch()
        .await?;
    }

    Ok(())
}

/// Cancels the drafts of a customer whose account was removed, once per message.
#[derive(Queueable)]
pub struct CancelDraftsOfDepartedCustomer {
    /// The outbox message being consumed: the inbox's idempotency key.
    pub message_id: Uuid,
    pub customer_id: Uuid,
}

#[job(name = "sales.cancel_drafts_of_departed_customer", tries = 5, backoff = [10.seconds(), 1.minutes(), 5.minutes()])]
impl CancelDraftsOfDepartedCustomer {
    async fn handle(self) -> laravel::Result<()> {
        let cancel = CancelCustomerDrafts::new(
            LaravelOrderRepository,
            LaravelClock,
            OutboxOrderEvents,
            LaravelUnitOfWork,
        );

        inbox::once("sales.cancel_drafts_of_departed_customer", self.message_id, async || {
            let output = cancel
                .execute(
                    &Actor::system(),
                    CancelCustomerDraftsCommand {
                        customer_id: self.customer_id,
                    },
                )
                .await
                .map_err(into_laravel)?;

            tracing::info!(customer = %self.customer_id, cancelled = output.cancelled.len(), "departed customer's drafts cancelled");

            Ok(())
        })
        .await?;

        Ok(())
    }
}
