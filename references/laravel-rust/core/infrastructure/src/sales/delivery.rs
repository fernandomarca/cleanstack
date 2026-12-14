use super::{OrderCancelled, OrderCancelledV1, OrderDraftedV1, OrderPlaced, OrderPlacedV1};
use crate::outbox::OutboxMessageModel;

/// Turns a stored sales event into the framework events and broadcasts it triggers.
pub(crate) async fn deliver(message: &OutboxMessageModel) -> laravel::Result<()> {
    match (message.event_type.as_str(), message.event_version) {
        ("sales.order_drafted", 1) => {
            let event: OrderDraftedV1 = message.read()?;

            tracing::info!(order_id = %event.order_id, "order drafted");
        }
        ("sales.order_placed", 1) => {
            let event: OrderPlacedV1 = message.read()?;

            OrderPlaced {
                order_id: event.order_id,
                customer_id: event.customer_id,
                total_minor: event.total_minor,
                currency: event.currency,
            }
            .dispatch()
            .await?;
        }
        ("sales.order_cancelled", 1) => {
            let event: OrderCancelledV1 = message.read()?;

            OrderCancelled {
                order_id: event.order_id,
                customer_id: event.customer_id,
            }
            .dispatch()
            .await?;
        }
        (other, version) => {
            return Err(laravel::Error::msg(format!("unknown sales event `{other}` v{version}")));
        }
    }

    Ok(())
}
