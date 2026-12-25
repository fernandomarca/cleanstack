//! Sales' framework events: what delivery turns stored integration events into, for the
//! audit listeners (queued, in `listeners`) and the customer's private broadcast
//! channel. The shapes match the Laravel for Rust reference's, and they serialize
//! because the listener job carries them through the queue and the broadcast carries
//! them over Redis pub/sub.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderPlaced {
    pub order_id: Uuid,
    pub customer_id: Uuid,
    pub total_minor: i64,
    pub currency: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderCancelled {
    pub order_id: Uuid,
    pub customer_id: Uuid,
}
