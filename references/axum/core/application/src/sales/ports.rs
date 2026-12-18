use std::future::Future;

use domain::sales::{Currency, CustomerId, Money, Order, OrderId, Sku};

use super::OrderSummary;
use crate::Page;
use crate::ports::Result;

pub trait OrderRepository: Send + Sync {
    fn find(&self, id: OrderId) -> impl Future<Output = Result<Option<Order>>> + Send;

    /// The customer's orders still in draft, oldest first.
    fn drafts_of(&self, customer: CustomerId) -> impl Future<Output = Result<Vec<Order>>> + Send;

    /// Stores a new order and returns its stored version (1).
    fn add(&self, order: &Order) -> impl Future<Output = Result<u64>> + Send;

    /// Stores changes only if nobody saved the order since it was loaded (`order.version()`),
    /// and returns the new version. Fails with `ApplicationError::Conflict` otherwise.
    fn save(&self, order: &Order) -> impl Future<Output = Result<u64>> + Send;
}

/// Read side for orders. `customer` limits the results to one customer's orders.
pub trait OrderQueries: Send + Sync {
    fn list(
        &self,
        customer: Option<CustomerId>,
        page: u64,
        per_page: u64,
    ) -> impl Future<Output = Result<Page<OrderSummary>>> + Send;
}

/// The sales price list: what a SKU costs in a currency. Sales sets its own prices; customers
/// never choose them.
pub trait PriceList: Send + Sync {
    /// `None` when the SKU is not for sale in that currency.
    fn price_of(&self, sku: &Sku, currency: Currency) -> impl Future<Output = Result<Option<Money>>> + Send;
}
