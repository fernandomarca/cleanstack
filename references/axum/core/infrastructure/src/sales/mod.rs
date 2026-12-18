//! Sales adapters: the `orders`, `order_lines` and `prices` tables, delivery of order
//! events, and sales' reactions to other contexts' events.

mod adapters;
mod consumers;
mod delivery;
mod events;
mod integration;
mod listeners;
mod model;
mod seed;

pub use adapters::{OutboxOrderEvents, SeaOrmOrderQueries, SeaOrmOrderRepository, SeaOrmPriceList};
pub use consumers::CancelDraftsOfDepartedCustomer;
pub(crate) use consumers::consume;
pub(crate) use delivery::deliver;
pub use events::{OrderCancelled, OrderPlaced};
pub use integration::{OrderCancelledV1, OrderDraftedV1, OrderPlacedV1};
pub use listeners::{LogOrderEvent, OrderEvent};
pub use model::{OrderLineModel, OrderModel, PriceModel};
pub use seed::seed_price_if_absent;
