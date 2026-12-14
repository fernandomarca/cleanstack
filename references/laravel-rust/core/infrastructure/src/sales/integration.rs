//! Sales' published language: the events other contexts and systems may consume. Each type is
//! one version of one event; change it only compatibly, or add the next version beside it.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::outbox::IntegrationEvent;

/// `sales.order_drafted`, version 1.
#[derive(Debug, Serialize, Deserialize)]
pub struct OrderDraftedV1 {
    pub order_id: Uuid,
    pub customer_id: Uuid,
}

impl IntegrationEvent for OrderDraftedV1 {
    const TYPE: &'static str = "sales.order_drafted";
    const VERSION: i32 = 1;

    fn aggregate_id(&self) -> Uuid {
        self.order_id
    }
}

/// `sales.order_placed`, version 1. `total_minor` is in the currency's minor unit (cents).
#[derive(Debug, Serialize, Deserialize)]
pub struct OrderPlacedV1 {
    pub order_id: Uuid,
    pub customer_id: Uuid,
    pub total_minor: i64,
    /// ISO 4217: `BRL`, `EUR` or `USD`.
    pub currency: String,
}

impl IntegrationEvent for OrderPlacedV1 {
    const TYPE: &'static str = "sales.order_placed";
    const VERSION: i32 = 1;

    fn aggregate_id(&self) -> Uuid {
        self.order_id
    }
}

/// `sales.order_cancelled`, version 1.
#[derive(Debug, Serialize, Deserialize)]
pub struct OrderCancelledV1 {
    pub order_id: Uuid,
    pub customer_id: Uuid,
}

impl IntegrationEvent for OrderCancelledV1 {
    const TYPE: &'static str = "sales.order_cancelled";
    const VERSION: i32 = 1;

    fn aggregate_id(&self) -> Uuid {
        self.order_id
    }
}
