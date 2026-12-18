//! Sales: customers' orders, from draft to placed or cancelled.

mod money;
mod order;

pub use money::{Currency, Money};
pub use order::{CustomerId, Order, OrderError, OrderEvent, OrderId, OrderLine, OrderStatus, Quantity, Sku};
