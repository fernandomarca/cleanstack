use laravel::event::Event;
use uuid::Uuid;

/// Broadcast to the customer's private channel, so their open pages can refresh.
#[derive(Event)]
#[event(broadcast(private = "orders.{customer_id}"))]
pub struct OrderPlaced {
    pub order_id: Uuid,
    pub customer_id: Uuid,
    pub total_minor: i64,
    pub currency: String,
}

#[derive(Event)]
#[event(broadcast(private = "orders.{customer_id}"))]
pub struct OrderCancelled {
    pub order_id: Uuid,
    pub customer_id: Uuid,
}
