//! The `users` table, mirroring the Laravel for Rust reference's first migration. Its
//! `sessions` table stays out: a full-stack project's sessions live in Redis
//! (tower-sessions), on a store of their own, and the framework's cache and jobs tables
//! have no counterpart here at all.

use sea_orm_migration::{prelude::*, schema::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table("users")
                    .col(pk_uuid("id"))
                    .col(string_len("name", 255))
                    .col(string_len_uniq("email", 255))
                    .col(timestamp_with_time_zone_null("email_verified_at"))
                    .col(string_len("password", 255))
                    .col(string_len("role", 16).default("member"))
                    .col(string_len_null("remember_token", 100))
                    .col(timestamp_with_time_zone("created_at"))
                    .col(timestamp_with_time_zone("updated_at"))
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.drop_table(Table::drop().table("users").to_owned()).await
    }
}
