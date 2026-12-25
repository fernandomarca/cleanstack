//! Turns a stored sales event into the jobs it triggers and the broadcast it
//! makes: the audit listener for a placed or cancelled order, and the
//! `OrderPlaced`/`OrderCancelled` event on the customer's `private-orders`
//! channel. A drafted order only logs, as in the Laravel for Rust reference.
//! Dispatching and publishing happen inside the relay's transaction, so a queue
//! or a broadcaster that refuses fails the delivery and the relay retries the
//! message; a retried delivery may therefore broadcast twice (at-least-once).
//! With realtime off (`BROADCAST_CONNECTION=log`) publishing only records in the
//! log and never fails the delivery.

use super::listeners::{LogOrderEvent, OrderEvent};
use super::{OrderCancelled, OrderCancelledV1, OrderDraftedV1, OrderPlaced, OrderPlacedV1};
use crate::broadcast::{BroadcastEvent, Broadcaster, orders_channel};
use crate::outbox::OutboxMessage;
use crate::queue::{self, Job};
use crate::shared::{Error, Result};

pub(crate) async fn deliver(broadcaster: &Broadcaster, message: &OutboxMessage) -> Result<()> {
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
            let placed = OrderPlaced {
                order_id: event.order_id,
                customer_id: event.customer_id,
                total_minor: event.total_minor,
                currency: event.currency,
            };
            queue::dispatch(Job::LogOrderEvent(LogOrderEvent {
                event: OrderEvent::Placed(placed.clone()),
                correlation_id,
            }))
            .await?;
            broadcaster
                .publish(BroadcastEvent::new(
                    orders_channel(placed.customer_id),
                    "OrderPlaced",
                    placed,
                )?)
                .await?;
        }
        ("sales.order_cancelled", 1) => {
            let event: OrderCancelledV1 = message.read()?;
            let cancelled = OrderCancelled {
                order_id: event.order_id,
                customer_id: event.customer_id,
            };
            queue::dispatch(Job::LogOrderEvent(LogOrderEvent {
                event: OrderEvent::Cancelled(cancelled),
                correlation_id,
            }))
            .await?;
            broadcaster
                .publish(BroadcastEvent::new(
                    orders_channel(cancelled.customer_id),
                    "OrderCancelled",
                    cancelled,
                )?)
                .await?;
        }
        (other, version) => {
            return Err(Error::msg(format!("unknown sales event `{other}` v{version}")));
        }
    }

    Ok(())
}
