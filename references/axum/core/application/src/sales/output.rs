use domain::sales::{Order, OrderError};
use jiff::Timestamp;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

/// An order with its lines. Amounts are in the currency's minor unit (cents).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct OrderOutput {
    pub id: Uuid,
    pub customer_id: Uuid,
    /// `draft`, `placed` or `cancelled`.
    pub status: String,
    /// ISO 4217 code: `BRL`, `EUR` or `USD`.
    pub currency: String,
    pub lines: Vec<OrderLineOutput>,
    pub total_minor: i64,
    /// Send it back as `expected_version` to make sure nobody changed the order meanwhile.
    pub version: u64,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub placed_at: Option<Timestamp>,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub cancelled_at: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct OrderLineOutput {
    pub sku: String,
    pub quantity: u32,
    pub unit_price_minor: i64,
    pub subtotal_minor: i64,
}

impl OrderOutput {
    /// Describes `order` as stored at `version`.
    pub fn new(order: &Order, version: u64) -> Result<Self, OrderError> {
        let lines = order
            .lines()
            .iter()
            .map(|line| {
                Ok(OrderLineOutput {
                    sku: line.sku().as_str().to_owned(),
                    quantity: line.quantity().value(),
                    unit_price_minor: line.unit_price().minor(),
                    subtotal_minor: line.subtotal()?.minor(),
                })
            })
            .collect::<Result<_, OrderError>>()?;

        Ok(Self {
            id: order.id().value(),
            customer_id: order.customer().value(),
            status: order.status().as_str().to_owned(),
            currency: order.currency().code().to_owned(),
            lines,
            total_minor: order.total()?.minor(),
            version,
            placed_at: order.placed_at(),
            cancelled_at: order.cancelled_at(),
        })
    }
}
