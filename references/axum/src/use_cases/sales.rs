//! Composition of the sales context's use cases.

use application::sales::{AddOrderLine, CancelOrder, CreateOrder, GetOrder, ListOrders, PlaceOrder};
use infrastructure::sales::{OutboxOrderEvents, SeaOrmOrderQueries, SeaOrmOrderRepository, SeaOrmPriceList};
use infrastructure::shared::{Database, SystemClock, Uuid7IdGenerator};

use super::{Transaction, transaction};

type Orders = SeaOrmOrderRepository;

pub fn create_order(db: &Database) -> CreateOrder<Orders, Uuid7IdGenerator, OutboxOrderEvents, Transaction> {
    CreateOrder::new(
        SeaOrmOrderRepository::new(db.clone()),
        Uuid7IdGenerator,
        OutboxOrderEvents::new(db.clone()),
        transaction(db),
    )
}

pub fn add_order_line(db: &Database) -> AddOrderLine<Orders, SeaOrmPriceList, OutboxOrderEvents, Transaction> {
    AddOrderLine::new(
        SeaOrmOrderRepository::new(db.clone()),
        SeaOrmPriceList::new(db.clone()),
        OutboxOrderEvents::new(db.clone()),
        transaction(db),
    )
}

pub fn place_order(db: &Database) -> PlaceOrder<Orders, SystemClock, OutboxOrderEvents, Transaction> {
    PlaceOrder::new(
        SeaOrmOrderRepository::new(db.clone()),
        SystemClock,
        OutboxOrderEvents::new(db.clone()),
        transaction(db),
    )
}

pub fn cancel_order(db: &Database) -> CancelOrder<Orders, SystemClock, OutboxOrderEvents, Transaction> {
    CancelOrder::new(
        SeaOrmOrderRepository::new(db.clone()),
        SystemClock,
        OutboxOrderEvents::new(db.clone()),
        transaction(db),
    )
}

pub fn get_order(db: &Database) -> GetOrder<Orders> {
    GetOrder::new(SeaOrmOrderRepository::new(db.clone()))
}

pub fn list_orders(db: &Database) -> ListOrders<SeaOrmOrderQueries> {
    ListOrders::new(SeaOrmOrderQueries::new(db.clone()))
}
