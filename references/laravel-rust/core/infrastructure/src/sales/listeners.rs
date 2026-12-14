use laravel::event::{Event, listener};

use super::{OrderCancelled, OrderPlaced};

#[listener]
pub async fn log_order_placed(event: Event<OrderPlaced>) {
    tracing::info!(order_id = %event.order_id, total_minor = event.total_minor, currency = event.currency, "order placed");
}

#[listener]
pub async fn log_order_cancelled(event: Event<OrderCancelled>) {
    tracing::info!(order_id = %event.order_id, "order cancelled");
}
