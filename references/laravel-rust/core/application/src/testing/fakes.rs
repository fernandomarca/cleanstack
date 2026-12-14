use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

// cleanstack:skip:start
use domain::sales::{Currency, CustomerId, Money, Order, OrderId, OrderLine, OrderStatus, Sku};
// cleanstack:skip:end
use jiff::Timestamp;
use uuid::Uuid;

use crate::ports::{BoxFuture, Clock, EventPublisher, IdGenerator, Result, UnitOfWork};
// cleanstack:skip:start
use crate::sales::OrderSummary;
use crate::sales::ports::{OrderQueries, OrderRepository, PriceList};
// cleanstack:skip:end
use crate::Actor;
// cleanstack:skip:start
use crate::{ApplicationError, Page};
// cleanstack:skip:end

/// An admin actor that no fake store contains.
pub fn admin() -> Actor {
    Actor {
        id: Uuid::from_u128(0xA0),
        is_admin: true,
    }
}

/// A member actor that no fake store contains.
pub fn member() -> Actor {
    Actor {
        id: Uuid::from_u128(0xB0),
        is_admin: false,
    }
}

/// Runs the work directly and counts how many times a transaction was requested.
#[derive(Clone, Default)]
pub struct InlineTransaction {
    runs: Arc<AtomicUsize>,
}

impl InlineTransaction {
    pub fn runs(&self) -> usize {
        self.runs.load(Ordering::SeqCst)
    }
}

impl UnitOfWork for InlineTransaction {
    fn run<'a, T: Send + 'a>(&'a self, work: BoxFuture<'a, Result<T>>) -> BoxFuture<'a, Result<T>> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        work
    }
}

pub struct FixedClock(pub Timestamp);

impl Default for FixedClock {
    fn default() -> Self {
        Self(Timestamp::from_second(1_800_000_000).unwrap())
    }
}

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.0
    }
}

/// Hands out ids 1, 2, 3...
#[derive(Clone, Default)]
pub struct SequentialIds {
    last: Arc<AtomicU64>,
}

impl IdGenerator for SequentialIds {
    fn next(&self) -> Uuid {
        Uuid::from_u128(u128::from(self.last.fetch_add(1, Ordering::SeqCst) + 1))
    }
}

#[derive(Clone)]
pub struct RecordedEvents<E> {
    events: Arc<Mutex<Vec<E>>>,
}

impl<E> Default for RecordedEvents<E> {
    fn default() -> Self {
        Self { events: Arc::default() }
    }
}

impl<E: Clone> RecordedEvents<E> {
    pub fn all(&self) -> Vec<E> {
        self.events.lock().unwrap().clone()
    }
}

impl<E: Send + 'static> EventPublisher<E> for RecordedEvents<E> {
    async fn publish(&self, events: Vec<E>) -> Result<()> {
        self.events.lock().unwrap().extend(events);
        Ok(())
    }
}

// cleanstack:skip:start
#[derive(Clone)]
struct StoredOrder {
    customer: CustomerId,
    currency: Currency,
    status: OrderStatus,
    lines: Vec<OrderLine>,
    placed_at: Option<Timestamp>,
    cancelled_at: Option<Timestamp>,
    version: u64,
}

impl StoredOrder {
    fn of(order: &Order, version: u64) -> Self {
        Self {
            customer: order.customer(),
            currency: order.currency(),
            status: order.status(),
            lines: order.lines().to_vec(),
            placed_at: order.placed_at(),
            cancelled_at: order.cancelled_at(),
            version,
        }
    }

    fn restore(&self, id: OrderId) -> Order {
        Order::restore(
            id,
            self.customer,
            self.currency,
            self.status,
            self.lines.clone(),
            self.placed_at,
            self.cancelled_at,
            self.version,
        )
    }
}

/// Orders in insertion order, refusing stale saves like a real store must.
#[derive(Clone, Default)]
pub struct InMemoryOrders {
    rows: Arc<Mutex<Vec<(OrderId, StoredOrder)>>>,
}

impl OrderRepository for InMemoryOrders {
    async fn find(&self, id: OrderId) -> Result<Option<Order>> {
        let rows = self.rows.lock().unwrap();

        Ok(rows
            .iter()
            .find(|(stored, _)| *stored == id)
            .map(|(_, order)| order.restore(id)))
    }

    async fn drafts_of(&self, customer: CustomerId) -> Result<Vec<Order>> {
        let rows = self.rows.lock().unwrap();

        Ok(rows
            .iter()
            .filter(|(_, order)| order.customer == customer && order.status == OrderStatus::Draft)
            .map(|(id, order)| order.restore(*id))
            .collect())
    }

    async fn add(&self, order: &Order) -> Result<u64> {
        self.rows.lock().unwrap().push((order.id(), StoredOrder::of(order, 1)));
        Ok(1)
    }

    async fn save(&self, order: &Order) -> Result<u64> {
        let mut rows = self.rows.lock().unwrap();
        let (_, stored) = rows
            .iter_mut()
            .find(|(id, _)| *id == order.id())
            .ok_or(ApplicationError::NotFound)?;

        if stored.version != order.version() {
            return Err(ApplicationError::Conflict);
        }

        *stored = StoredOrder::of(order, order.version() + 1);

        Ok(stored.version)
    }
}

impl OrderQueries for InMemoryOrders {
    async fn list(&self, customer: Option<CustomerId>, page: u64, per_page: u64) -> Result<Page<OrderSummary>> {
        let rows = self.rows.lock().unwrap();
        let matches: Vec<_> = rows
            .iter()
            .filter(|(_, order)| customer.is_none_or(|customer| order.customer == customer))
            .collect();

        let total = matches.len() as u64;
        let items = matches
            .into_iter()
            .skip(((page - 1) * per_page) as usize)
            .take(per_page as usize)
            .map(|(id, stored)| {
                let order = stored.restore(*id);

                OrderSummary {
                    id: id.value(),
                    customer_id: stored.customer.value(),
                    status: stored.status.as_str().to_owned(),
                    currency: stored.currency.code().to_owned(),
                    total_minor: order.total().map(|total| total.minor()).unwrap_or_default(),
                    line_count: stored.lines.len() as u64,
                    version: stored.version,
                    placed_at: stored.placed_at,
                }
            })
            .collect();

        Ok(Page {
            items,
            total,
            per_page,
            current_page: page,
        })
    }
}

/// A price list holding exactly the prices it was given.
#[derive(Clone, Default)]
pub struct InMemoryPrices {
    prices: Arc<Mutex<Vec<(String, Currency, i64)>>>,
}

impl InMemoryPrices {
    /// Prices `(sku, currency, minor)`, such as `("AB-1", Currency::Brl, 1250)`.
    pub fn with(prices: &[(&str, Currency, i64)]) -> Self {
        let list = Self::default();
        list.prices.lock().unwrap().extend(
            prices
                .iter()
                .map(|(sku, currency, minor)| ((*sku).to_owned(), *currency, *minor)),
        );
        list
    }
}

impl PriceList for InMemoryPrices {
    async fn price_of(&self, sku: &Sku, currency: Currency) -> Result<Option<Money>> {
        let prices = self.prices.lock().unwrap();

        prices
            .iter()
            .find(|(listed, listed_currency, _)| listed == sku.as_str() && *listed_currency == currency)
            .map(|(_, _, minor)| Money::new(*minor, currency).map_err(ApplicationError::from))
            .transpose()
    }
}
// cleanstack:skip:end
