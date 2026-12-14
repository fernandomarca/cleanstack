//! Sales adapters: the `orders`, `order_lines` and `prices` tables, delivery of order events,
//! and sales' reactions to other contexts' events.

mod adapters;
mod consumers;
mod delivery;
mod events;
mod integration;
mod listeners;
mod model;

pub use adapters::{LaravelOrderQueries, LaravelOrderRepository, LaravelPriceList, OutboxOrderEvents};
pub use consumers::CancelDraftsOfDepartedCustomer;
pub(crate) use consumers::consume;
pub(crate) use delivery::deliver;
pub use events::{OrderCancelled, OrderPlaced};
pub use integration::{OrderCancelledV1, OrderDraftedV1, OrderPlacedV1};
pub use listeners::{log_order_cancelled, log_order_placed};
pub use model::{OrderLineModel, OrderModel, PriceFactory, PriceModel};
