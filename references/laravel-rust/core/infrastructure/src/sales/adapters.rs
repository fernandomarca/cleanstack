use std::collections::HashMap;

use application::ports::{EventPublisher, Result};
use application::sales::OrderSummary;
use application::sales::ports::{OrderQueries, OrderRepository, PriceList};
use application::{ApplicationError, Page};
use domain::sales::{Currency, CustomerId, Money, Order, OrderEvent, OrderId, OrderLine, OrderStatus, Quantity, Sku};
use laravel::model::{create, update};
use uuid::Uuid;

use super::{OrderCancelledV1, OrderDraftedV1, OrderLineModel, OrderModel, OrderPlacedV1, PriceModel};
use crate::outbox;
use crate::shared::infrastructure;

pub struct LaravelOrderRepository;

impl OrderRepository for LaravelOrderRepository {
    async fn find(&self, id: OrderId) -> Result<Option<Order>> {
        let Some(model) = OrderModel::find(id.value()).await.map_err(infrastructure)? else {
            return Ok(None);
        };

        let lines = lines_of(id.value()).await?;

        Ok(Some(to_domain(model, lines)?))
    }

    async fn drafts_of(&self, customer: CustomerId) -> Result<Vec<Order>> {
        let drafts = OrderModel::query()
            .filter(OrderModel::customer_id.eq(customer.value()) & OrderModel::status.eq(OrderStatus::Draft.as_str()))
            .order_by(OrderModel::created_at)
            .order_by(OrderModel::id)
            .get()
            .await
            .map_err(infrastructure)?;

        let mut orders = Vec::with_capacity(drafts.len());
        for model in drafts {
            let lines = lines_of(model.id).await?;
            orders.push(to_domain(model, lines)?);
        }

        Ok(orders)
    }

    async fn add(&self, order: &Order) -> Result<u64> {
        create!(OrderModel {
            id: order.id().value(),
            customer_id: order.customer().value(),
            currency: order.currency().code(),
            status: order.status().as_str(),
            version: 1_i64,
            placed_at: order.placed_at(),
            cancelled_at: order.cancelled_at(),
        })
        .await
        .map_err(infrastructure)?;

        insert_lines(order).await?;

        Ok(1)
    }

    async fn save(&self, order: &Order) -> Result<u64> {
        let stored = order.version() as i64;
        let updated = update!(
            OrderModel::query().filter(OrderModel::id.eq(order.id().value()) & OrderModel::version.eq(stored)) {
                status: order.status().as_str(),
                placed_at: order.placed_at(),
                cancelled_at: order.cancelled_at(),
                version: stored + 1,
            }
        )
        .await
        .map_err(infrastructure)?;

        if updated == 0 {
            let exists = OrderModel::find(order.id().value())
                .await
                .map_err(infrastructure)?
                .is_some();

            return Err(if exists {
                ApplicationError::Conflict
            } else {
                ApplicationError::NotFound
            });
        }

        OrderLineModel::query()
            .filter(OrderLineModel::order_id.eq(order.id().value()))
            .delete()
            .await
            .map_err(infrastructure)?;
        insert_lines(order).await?;

        Ok(order.version() + 1)
    }
}

pub struct LaravelOrderQueries;

impl OrderQueries for LaravelOrderQueries {
    async fn list(&self, customer: Option<CustomerId>, page: u64, per_page: u64) -> Result<Page<OrderSummary>> {
        let paginator = OrderModel::query()
            .filter(customer.map(|customer| OrderModel::customer_id.eq(customer.value())))
            .order_by(OrderModel::created_at.desc())
            .order_by(OrderModel::id.desc())
            .paginate(per_page)
            .page(Some(page))
            .await
            .map_err(infrastructure)?;

        let ids: Vec<Uuid> = paginator.items().iter().map(|order| order.id).collect();
        let mut totals: HashMap<Uuid, (i64, u64)> = HashMap::new();

        for line in OrderLineModel::query()
            .filter(OrderLineModel::order_id.is_in(ids))
            .get()
            .await
            .map_err(infrastructure)?
        {
            let entry = totals.entry(line.order_id).or_default();
            entry.0 += line.unit_price_minor * i64::from(line.quantity);
            entry.1 += 1;
        }

        let total = paginator.total();
        let items = paginator
            .items()
            .iter()
            .map(|order| {
                let (total_minor, line_count) = totals.get(&order.id).copied().unwrap_or_default();

                OrderSummary {
                    id: order.id,
                    customer_id: order.customer_id,
                    status: order.status.clone(),
                    currency: order.currency.clone(),
                    total_minor,
                    line_count,
                    version: order.version as u64,
                    placed_at: order.placed_at,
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

/// Stores order events in the outbox, inside the use case's transaction.
pub struct OutboxOrderEvents;

impl EventPublisher<OrderEvent> for OutboxOrderEvents {
    async fn publish(&self, events: Vec<OrderEvent>) -> Result<()> {
        for event in events {
            match event {
                OrderEvent::Drafted { order_id, customer } => {
                    outbox::record(&OrderDraftedV1 {
                        order_id: order_id.value(),
                        customer_id: customer.value(),
                    })
                    .await
                }
                OrderEvent::Placed {
                    order_id,
                    customer,
                    total,
                } => {
                    outbox::record(&OrderPlacedV1 {
                        order_id: order_id.value(),
                        customer_id: customer.value(),
                        total_minor: total.minor(),
                        currency: total.currency().code().to_owned(),
                    })
                    .await
                }
                OrderEvent::Cancelled { order_id, customer } => {
                    outbox::record(&OrderCancelledV1 {
                        order_id: order_id.value(),
                        customer_id: customer.value(),
                    })
                    .await
                }
            }
            .map_err(infrastructure)?;
        }

        Ok(())
    }
}

/// The sales price list, stored in the `prices` table.
pub struct LaravelPriceList;

impl PriceList for LaravelPriceList {
    async fn price_of(&self, sku: &Sku, currency: Currency) -> Result<Option<Money>> {
        let price = PriceModel::query()
            .filter(PriceModel::sku.eq(sku.as_str()) & PriceModel::currency.eq(currency.code()))
            .first()
            .await
            .map_err(infrastructure)?;

        Ok(price
            .map(|price| Money::new(price.unit_price_minor, currency))
            .transpose()?)
    }
}

async fn lines_of(order_id: Uuid) -> Result<Vec<OrderLineModel>> {
    OrderLineModel::query()
        .filter(OrderLineModel::order_id.eq(order_id))
        .order_by(OrderLineModel::position)
        .get()
        .await
        .map_err(infrastructure)
}

async fn insert_lines(order: &Order) -> Result<()> {
    for (position, line) in order.lines().iter().enumerate() {
        create!(OrderLineModel {
            order_id: order.id().value(),
            position: position as i32,
            sku: line.sku().as_str(),
            quantity: line.quantity().value() as i32,
            unit_price_minor: line.unit_price().minor(),
        })
        .await
        .map_err(infrastructure)?;
    }

    Ok(())
}

fn to_domain(model: OrderModel, lines: Vec<OrderLineModel>) -> Result<Order> {
    let currency = Currency::parse(&model.currency)?;
    let status = OrderStatus::parse(&model.status)
        .ok_or_else(|| infrastructure(laravel::Error::msg(format!("unknown order status `{}`", model.status))))?;

    let lines = lines
        .into_iter()
        .map(|line| {
            Ok(OrderLine::new(
                Sku::parse(&line.sku)?,
                Quantity::new(line.quantity as u32)?,
                Money::new(line.unit_price_minor, currency)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;

    Ok(Order::restore(
        OrderId::new(model.id),
        CustomerId::new(model.customer_id),
        currency,
        status,
        lines,
        model.placed_at,
        model.cancelled_at,
        model.version as u64,
    ))
}
