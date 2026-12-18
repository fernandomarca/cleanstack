//! What sales does when other contexts publish events: an anticorruption layer. Sales
//! reads each foreign event with its own small type, takes only the fields it needs,
//! and turns it into one of its own use cases, run by an idempotent queued job — the
//! same shape as the Laravel for Rust reference. Dispatching happens inside the
//! relay's transaction, so a queue that refuses the job fails the delivery and the
//! relay retries the message; the job itself is idempotent through the inbox, so
//! running a moment before the relay marks the message published changes nothing.

use application::Actor;
use application::sales::{CancelCustomerDrafts, CancelCustomerDraftsCommand};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{OutboxOrderEvents, SeaOrmOrderRepository};
use crate::inbox;
use crate::outbox::OutboxMessage;
use crate::queue::{self, Job};
use crate::shared::{self, Database, Result, SeaOrmUnitOfWork, SystemClock};

/// Sales' view of `identity.user_removed` v1: a customer who left.
#[derive(Deserialize)]
struct CustomerLeft {
    #[serde(rename = "user_id")]
    customer_id: Uuid,
}

/// Queues sales' reaction to another context's event; ignores the events sales
/// doesn't follow.
pub(crate) async fn consume(message: &OutboxMessage) -> Result<()> {
    if let ("identity.user_removed", 1) = (message.event_type.as_str(), message.event_version) {
        let event: CustomerLeft = message.read()?;
        queue::dispatch(Job::CancelDraftsOfDepartedCustomer(CancelDraftsOfDepartedCustomer {
            message_id: message.id,
            customer_id: event.customer_id,
            correlation_id: message.correlation_id.clone(),
        }))
        .await?;
    }

    Ok(())
}

/// Cancels the drafts of a customer whose account was removed, once per message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelDraftsOfDepartedCustomer {
    /// The outbox message being consumed: the inbox's idempotency key.
    pub message_id: Uuid,
    pub customer_id: Uuid,
    /// The request that removed the customer, traced through the outbox into this job.
    pub correlation_id: Option<String>,
}

impl CancelDraftsOfDepartedCustomer {
    pub(crate) async fn handle(&self, db: &Database) -> Result<()> {
        let cancel = CancelCustomerDrafts::new(
            SeaOrmOrderRepository::new(db.clone()),
            SystemClock,
            OutboxOrderEvents::new(db.clone()),
            SeaOrmUnitOfWork::new(db.clone()),
        );
        let customer_id = self.customer_id;

        let ran = inbox::once(
            db,
            "sales.cancel_drafts_of_departed_customer",
            self.message_id,
            Box::pin(async {
                let output = cancel
                    .execute(&Actor::system(), CancelCustomerDraftsCommand { customer_id })
                    .await
                    .map_err(shared::from_application)?;

                tracing::info!(
                    customer = %customer_id,
                    cancelled = output.cancelled.len(),
                    correlation_id = self.correlation_id.as_deref().unwrap_or_default(),
                    "departed customer's drafts cancelled"
                );
                Ok(())
            }),
        )
        .await?;

        if !ran {
            tracing::debug!(customer = %customer_id, "drafts already cancelled for this message");
        }
        Ok(())
    }
}
