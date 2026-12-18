//! Sales' audit listeners: one log line per order event, run as a queued job so the
//! relay that delivered the event does not wait on them. The Laravel for Rust
//! reference's listeners of the same names log the same lines.

use serde::{Deserialize, Serialize};

use super::{OrderCancelled, OrderPlaced};
use crate::shared::Result;

/// The order events the audit listener follows, as delivery hands them over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum OrderEvent {
    Placed(OrderPlaced),
    Cancelled(OrderCancelled),
}

/// Logs one order event: the audit trail's line for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogOrderEvent {
    pub event: OrderEvent,
    /// The request that caused the event, traced through the outbox into this job.
    pub correlation_id: Option<String>,
}

impl LogOrderEvent {
    pub(crate) async fn handle(&self) -> Result<()> {
        let correlation_id = self.correlation_id.as_deref().unwrap_or_default();
        match &self.event {
            OrderEvent::Placed(event) => tracing::info!(
                order_id = %event.order_id,
                total_minor = event.total_minor,
                currency = event.currency,
                correlation_id,
                "order placed"
            ),
            OrderEvent::Cancelled(event) => tracing::info!(
                order_id = %event.order_id,
                customer_id = %event.customer_id,
                correlation_id,
                "order cancelled"
            ),
        }
        Ok(())
    }
}
