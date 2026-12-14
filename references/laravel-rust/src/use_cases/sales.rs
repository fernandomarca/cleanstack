//! Composition of the sales context's use cases.

use application::sales::{AddOrderLine, CancelOrder, CreateOrder, GetOrder, ListOrders, PlaceOrder};
use infrastructure::sales::{LaravelOrderQueries, LaravelOrderRepository, LaravelPriceList, OutboxOrderEvents};
use infrastructure::shared::{LaravelClock, LaravelIdGenerator, LaravelUnitOfWork};

use super::Transaction;

type Orders = LaravelOrderRepository;

pub fn create_order() -> CreateOrder<Orders, LaravelIdGenerator, OutboxOrderEvents, Transaction> {
    CreateOrder::new(
        LaravelOrderRepository,
        LaravelIdGenerator,
        OutboxOrderEvents,
        LaravelUnitOfWork,
    )
}

pub fn add_order_line() -> AddOrderLine<Orders, LaravelPriceList, OutboxOrderEvents, Transaction> {
    AddOrderLine::new(
        LaravelOrderRepository,
        LaravelPriceList,
        OutboxOrderEvents,
        LaravelUnitOfWork,
    )
}

pub fn place_order() -> PlaceOrder<Orders, LaravelClock, OutboxOrderEvents, Transaction> {
    PlaceOrder::new(
        LaravelOrderRepository,
        LaravelClock,
        OutboxOrderEvents,
        LaravelUnitOfWork,
    )
}

pub fn cancel_order() -> CancelOrder<Orders, LaravelClock, OutboxOrderEvents, Transaction> {
    CancelOrder::new(
        LaravelOrderRepository,
        LaravelClock,
        OutboxOrderEvents,
        LaravelUnitOfWork,
    )
}

pub fn get_order() -> GetOrder<Orders> {
    GetOrder::new(LaravelOrderRepository)
}

pub fn list_orders() -> ListOrders<LaravelOrderQueries> {
    ListOrders::new(LaravelOrderQueries)
}
