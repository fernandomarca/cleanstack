//! Turns a stored sales event into the jobs it triggers: the audit listener for a
//! placed or cancelled order. A drafted order only logs, as in the Laravel for Rust
//! reference. Dispatching happens inside the relay's transaction, so a queue that
//! refuses the job fails the delivery and the relay retries the message. The
//! customer's private broadcast channel arrives in a later phase (ADR 0008).

use super::listeners::{LogOrderEvent, OrderEvent};
use super::{OrderCancelled, OrderCancelledV1, OrderDraftedV1, OrderPlaced, OrderPlacedV1};
use crate::outbox::OutboxMessage;
use crate::queue::{self, Job};
use crate::shared::{Error, Result};

pub(crate) async fn deliver(message: &OutboxMessage) -> Result<()> {
    let correlation_id = message.correlation_id.clone();
    match (message.event_type.as_str(), message.event_version) {
        ("sales.order_drafted", 1) => {
            let event: OrderDraftedV1 = message.read()?;
            tracing::info!(
                order_id = %event.order_id,
                correlation_id = correlation_id.as_deref().unwrap_or_default(),
                "order drafted"
            );
        }
        ("sales.order_placed", 1) => {
            let event: OrderPlacedV1 = message.read()?;
            queue::dispatch(Job::LogOrderEvent(LogOrderEvent {
                event: OrderEvent::Placed(OrderPlaced {
                    order_id: event.order_id,
                    customer_id: event.customer_id,
                    total_minor: event.total_minor,
                    currency: event.currency,
                }),
                correlation_id,
            }))
            .await?;
        }
        ("sales.order_cancelled", 1) => {
            let event: OrderCancelledV1 = message.read()?;
            queue::dispatch(Job::LogOrderEvent(LogOrderEvent {
                event: OrderEvent::Cancelled(OrderCancelled {
                    order_id: event.order_id,
                    customer_id: event.customer_id,
                }),
                correlation_id,
            }))
            .await?;
        }
        (other, version) => {
            return Err(Error::msg(format!("unknown sales event `{other}` v{version}")));
        }
    }

    Ok(())
}
