use std::collections::HashMap;

use application::ports::{EventPublisher, Result};
use application::sales::OrderSummary;
use application::sales::ports::{OrderQueries, OrderRepository, PriceList};
use application::{ApplicationError, Page};
use domain::sales::{Currency, CustomerId, Money, Order, OrderEvent, OrderId, OrderLine, OrderStatus, Quantity, Sku};
use sea_orm::sea_query::Expr;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Set};
use uuid::Uuid;

use super::model::{order, order_line, price};
use super::{OrderCancelledV1, OrderDraftedV1, OrderPlacedV1};
use crate::outbox;
use crate::shared::{self, Database, Error, infrastructure};

/// Orders in PostgreSQL through SeaORM. Stateless apart from the pool: when a unit of work
/// is running on the task, every call joins its ambient transaction instead.
#[derive(Clone)]
pub struct SeaOrmOrderRepository {
    db: Database,
}

impl SeaOrmOrderRepository {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

impl OrderRepository for SeaOrmOrderRepository {
    async fn find(&self, id: OrderId) -> Result<Option<Order>> {
        let Some(model) = order::Entity::find_by_id(id.value())
            .one(&shared::executor(self.db.pool()))
            .await
            .map_err(infrastructure)?
        else {
            return Ok(None);
        };

        let lines = self.lines_of(id.value()).await?;
        Ok(Some(to_domain(model, lines)?))
    }

    async fn drafts_of(&self, customer: CustomerId) -> Result<Vec<Order>> {
        let drafts = order::Entity::find()
            .filter(order::Column::CustomerId.eq(customer.value()))
            .filter(order::Column::Status.eq(OrderStatus::Draft.as_str()))
            .order_by_asc(order::Column::CreatedAt)
            .order_by_asc(order::Column::Id)
            .all(&shared::executor(self.db.pool()))
            .await
            .map_err(infrastructure)?;

        let mut orders = Vec::with_capacity(drafts.len());
        for model in drafts {
            let lines = self.lines_of(model.id).await?;
            orders.push(to_domain(model, lines)?);
        }

        Ok(orders)
    }

    async fn add(&self, order: &Order) -> Result<u64> {
        let now = shared::now_chrono();
        order::ActiveModel {
            id: Set(order.id().value()),
            customer_id: Set(order.customer().value()),
            currency: Set(order.currency().code().to_owned()),
            status: Set(order.status().as_str().to_owned()),
            version: Set(1),
            placed_at: Set(order.placed_at().map(shared::to_chrono)),
            cancelled_at: Set(order.cancelled_at().map(shared::to_chrono)),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(&shared::executor(self.db.pool()))
        .await
        .map_err(infrastructure)?;

        self.insert_lines(order).await?;
        Ok(1)
    }

    async fn save(&self, order: &Order) -> Result<u64> {
        let stored = order.version() as i64;
        let updated = order::Entity::update_many()
            .col_expr(order::Column::Status, Expr::value(order.status().as_str()))
            .col_expr(
                order::Column::PlacedAt,
                Expr::value(order.placed_at().map(shared::to_chrono)),
            )
            .col_expr(
                order::Column::CancelledAt,
                Expr::value(order.cancelled_at().map(shared::to_chrono)),
            )
            .col_expr(order::Column::Version, Expr::value(stored + 1))
            .col_expr(order::Column::UpdatedAt, Expr::value(shared::now_chrono()))
            .filter(order::Column::Id.eq(order.id().value()))
            .filter(order::Column::Version.eq(stored))
            .exec(&shared::executor(self.db.pool()))
            .await
            .map_err(infrastructure)?;

        if updated.rows_affected == 0 {
            let exists = order::Entity::find_by_id(order.id().value())
                .one(&shared::executor(self.db.pool()))
                .await
                .map_err(infrastructure)?
                .is_some();

            return Err(if exists {
                ApplicationError::Conflict
            } else {
                ApplicationError::NotFound
            });
        }

        order_line::Entity::delete_many()
            .filter(order_line::Column::OrderId.eq(order.id().value()))
            .exec(&shared::executor(self.db.pool()))
            .await
            .map_err(infrastructure)?;
        self.insert_lines(order).await?;

        Ok(order.version() + 1)
    }
}

impl SeaOrmOrderRepository {
    async fn lines_of(&self, order_id: Uuid) -> Result<Vec<order_line::Model>> {
        order_line::Entity::find()
            .filter(order_line::Column::OrderId.eq(order_id))
            .order_by_asc(order_line::Column::Position)
            .all(&shared::executor(self.db.pool()))
            .await
            .map_err(infrastructure)
    }

    async fn insert_lines(&self, order: &Order) -> Result<()> {
        let now = shared::now_chrono();
        for (position, line) in order.lines().iter().enumerate() {
            order_line::ActiveModel {
                id: Set(Uuid::now_v7()),
                order_id: Set(order.id().value()),
                position: Set(position as i32),
                sku: Set(line.sku().as_str().to_owned()),
                quantity: Set(line.quantity().value() as i32),
                unit_price_minor: Set(line.unit_price().minor()),
                created_at: Set(now),
                updated_at: Set(now),
            }
            .insert(&shared::executor(self.db.pool()))
            .await
            .map_err(infrastructure)?;
        }

        Ok(())
    }
}

#[derive(Clone)]
pub struct SeaOrmOrderQueries {
    db: Database,
}

impl SeaOrmOrderQueries {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

impl OrderQueries for SeaOrmOrderQueries {
    async fn list(&self, customer: Option<CustomerId>, page: u64, per_page: u64) -> Result<Page<OrderSummary>> {
        let (page, per_page) = Page::<OrderSummary>::bounds(page, per_page);

        let mut select = order::Entity::find();
        if let Some(customer) = customer {
            select = select.filter(order::Column::CustomerId.eq(customer.value()));
        }

        let executor = shared::executor(self.db.pool());
        let paginator = select
            .order_by_desc(order::Column::CreatedAt)
            .order_by_desc(order::Column::Id)
            .paginate(&executor, per_page);
        let total = paginator.num_items().await.map_err(infrastructure)?;
        let orders = paginator.fetch_page(page - 1).await.map_err(infrastructure)?;

        let ids: Vec<Uuid> = orders.iter().map(|order| order.id).collect();
        let mut totals: HashMap<Uuid, (i64, u64)> = HashMap::new();
        if !ids.is_empty() {
            for line in order_line::Entity::find()
                .filter(order_line::Column::OrderId.is_in(ids))
                .all(&shared::executor(self.db.pool()))
                .await
                .map_err(infrastructure)?
            {
                let entry = totals.entry(line.order_id).or_default();
                entry.0 += line.unit_price_minor * i64::from(line.quantity);
                entry.1 += 1;
            }
        }

        let items = orders
            .into_iter()
            .map(|order| {
                let (total_minor, line_count) = totals.get(&order.id).copied().unwrap_or_default();

                OrderSummary {
                    id: order.id,
                    customer_id: order.customer_id,
                    status: order.status,
                    currency: order.currency,
                    total_minor,
                    line_count,
                    version: order.version as u64,
                    placed_at: order.placed_at.map(shared::from_chrono),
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
#[derive(Clone)]
pub struct OutboxOrderEvents {
    db: Database,
}

impl OutboxOrderEvents {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

impl EventPublisher<OrderEvent> for OutboxOrderEvents {
    async fn publish(&self, events: Vec<OrderEvent>) -> Result<()> {
        for event in events {
            match event {
                OrderEvent::Drafted { order_id, customer } => {
                    outbox::record(
                        &self.db,
                        &OrderDraftedV1 {
                            order_id: order_id.value(),
                            customer_id: customer.value(),
                        },
                    )
                    .await
                }
                OrderEvent::Placed {
                    order_id,
                    customer,
                    total,
                } => {
                    outbox::record(
                        &self.db,
                        &OrderPlacedV1 {
                            order_id: order_id.value(),
                            customer_id: customer.value(),
                            total_minor: total.minor(),
                            currency: total.currency().code().to_owned(),
                        },
                    )
                    .await
                }
                OrderEvent::Cancelled { order_id, customer } => {
                    outbox::record(
                        &self.db,
                        &OrderCancelledV1 {
                            order_id: order_id.value(),
                            customer_id: customer.value(),
                        },
                    )
                    .await
                }
            }
            .map_err(infrastructure)?;
        }

        Ok(())
    }
}

/// The sales price list, stored in the `prices` table.
#[derive(Clone)]
pub struct SeaOrmPriceList {
    db: Database,
}

impl SeaOrmPriceList {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

impl PriceList for SeaOrmPriceList {
    async fn price_of(&self, sku: &Sku, currency: Currency) -> Result<Option<Money>> {
        let found = price::Entity::find()
            .filter(price::Column::Sku.eq(sku.as_str()))
            .filter(price::Column::Currency.eq(currency.code()))
            .one(&shared::executor(self.db.pool()))
            .await
            .map_err(infrastructure)?;

        Ok(found
            .map(|price| Money::new(price.unit_price_minor, currency))
            .transpose()?)
    }
}

fn to_domain(model: order::Model, lines: Vec<order_line::Model>) -> Result<Order> {
    let currency = Currency::parse(&model.currency)?;
    let status = OrderStatus::parse(&model.status)
        .ok_or_else(|| infrastructure(Error::msg(format!("unknown order status `{}`", model.status))))?;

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
        model.placed_at.map(shared::from_chrono),
        model.cancelled_at.map(shared::from_chrono),
        model.version as u64,
    ))
}
