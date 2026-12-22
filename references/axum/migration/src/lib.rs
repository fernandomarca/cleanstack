//! Database migrations in Rust, through `sea-orm-migration`: one module per migration,
//! named and sequenced like the Laravel for Rust reference's `database/migrations/`, so the
//! two references grow the same schema. The framework tables that reference carries for its
//! cache, its queue and its sessions have no counterpart here (ADR 0008): the queue lives
//! in Redis, and so do a full-stack project's sessions (tower-sessions).
//!
//! The console's `migrate` and `migrate:rollback` commands call the migrator through
//! `migrate` and `rollback` below, which is also how the test suites build their scratch
//! databases. `cleanstack sync` writes the module list from the files in this folder.

use infrastructure::shared::{Database, Result};
use sea_orm_migration::prelude::*;

mod m00010101_000000_create_users_table;
mod m20261209_152808_add_api_token_to_users_table;
// cleanstack:skip:start
mod m20261210_090000_create_orders_table;
// cleanstack:skip:end
mod m20261210_090100_create_outbox_messages_table;
mod m20261211_120000_add_delivery_state_to_outbox_messages_table;
mod m20261211_120100_create_inbox_messages_table;
// cleanstack:skip:start
mod m20261211_120200_create_prices_table;
// cleanstack:skip:end
mod m20261213_100000_add_version_to_users_table;

/// Every migration, in the sequence they apply: by name, which the UTC stamp in
/// each name makes the sequence they were created in. `cleanstack g aggregate` and
/// `g scaffold` add new ones here through `cleanstack sync`.
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m00010101_000000_create_users_table::Migration),
            Box::new(m20261209_152808_add_api_token_to_users_table::Migration),
            // cleanstack:skip:start
            Box::new(m20261210_090000_create_orders_table::Migration),
            // cleanstack:skip:end
            Box::new(m20261210_090100_create_outbox_messages_table::Migration),
            Box::new(m20261211_120000_add_delivery_state_to_outbox_messages_table::Migration),
            Box::new(m20261211_120100_create_inbox_messages_table::Migration),
            // cleanstack:skip:start
            Box::new(m20261211_120200_create_prices_table::Migration),
            // cleanstack:skip:end
            Box::new(m20261213_100000_add_version_to_users_table::Migration),
        ]
    }
}

/// Applies every pending migration.
pub async fn migrate(db: &Database) -> Result<()> {
    Ok(Migrator::up(db.pool(), None).await?)
}

/// Rolls back the last `steps` applied migrations.
pub async fn rollback(db: &Database, steps: u32) -> Result<()> {
    Ok(Migrator::down(db.pool(), Some(steps)).await?)
}
