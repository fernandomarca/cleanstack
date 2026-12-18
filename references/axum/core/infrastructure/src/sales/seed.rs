//! Seeding the price list for local development, behind the console's `db:seed`. The
//! seeder in `database/seeders/` decides the prices; this is the insert that keeps
//! SeaORM inside the crate. Idempotent by `(sku, currency)`, so `db:seed` can run
//! again without duplicating the list.

use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use uuid::Uuid;

use super::model::price;
use crate::shared::{self, Database, Result};

/// Inserts the price unless the SKU already has one in that currency; returns whether
/// it inserted. An existing price keeps its amount: seeding never reprices.
pub async fn seed_price_if_absent(db: &Database, sku: &str, currency: &str, unit_price_minor: i64) -> Result<bool> {
    let existing = price::Entity::find()
        .filter(price::Column::Sku.eq(sku))
        .filter(price::Column::Currency.eq(currency))
        .one(&shared::executor(db.pool()))
        .await?;
    if existing.is_some() {
        return Ok(false);
    }

    let now = shared::now_chrono();
    price::ActiveModel {
        id: Set(Uuid::now_v7()),
        sku: Set(sku.to_owned()),
        currency: Set(currency.to_owned()),
        unit_price_minor: Set(unit_price_minor),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&shared::executor(db.pool()))
    .await?;
    Ok(true)
}
