//! Sales use cases: drafting, filling, placing and cancelling orders, and reacting to customers
//! who leave.

mod add_order_line;
mod cancel_customer_drafts;
mod cancel_order;
mod create_order;
mod get_order;
mod list_orders;
mod output;
mod place_order;
pub mod ports;
#[cfg(test)]
mod tests;

pub use add_order_line::{AddOrderLine, AddOrderLineCommand};
pub use cancel_customer_drafts::{CancelCustomerDrafts, CancelCustomerDraftsCommand, CancelCustomerDraftsOutput};
pub use cancel_order::{CancelOrder, CancelOrderCommand};
pub use create_order::{CreateOrder, CreateOrderCommand};
pub use get_order::{GetOrder, GetOrderQuery};
pub use list_orders::{ListOrders, ListOrdersQuery, OrderSummary};
pub use output::{OrderLineOutput, OrderOutput};
pub use place_order::{PlaceOrder, PlaceOrderCommand};

use domain::sales::{CustomerId, Order, OrderId};
use uuid::Uuid;

use crate::{Actor, ApplicationError};
use ports::OrderRepository;

/// Loads an order the actor may see. Someone else's order is reported as missing, so its
/// existence is not revealed; admins may see every order when `admins_too` is set.
async fn load_visible<R: OrderRepository>(
    orders: &R,
    actor: &Actor,
    order_id: Uuid,
    admins_too: bool,
) -> Result<Order, ApplicationError> {
    let order = orders
        .find(OrderId::new(order_id))
        .await?
        .ok_or(ApplicationError::NotFound)?;

    if !order.is_owned_by(CustomerId::new(actor.id)) && !(admins_too && actor.is_admin) {
        return Err(ApplicationError::NotFound);
    }

    Ok(order)
}

/// Refuses a change based on a stale read: the client last saw `expected`, the store holds newer.
fn ensure_version(order: &Order, expected: Option<u64>) -> Result<(), ApplicationError> {
    match expected {
        Some(expected) if expected != order.version() => Err(ApplicationError::Conflict),
        _ => Ok(()),
    }
}
