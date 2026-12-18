use sea_orm_migration::{prelude::*, schema::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table("outbox_messages")
                    .add_column(integer("event_version").default(1))
                    .add_column(timestamp_with_time_zone_null("failed_at"))
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("outbox_messages_failed_at_index")
                    .table("outbox_messages")
                    .col("failed_at")
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_index(
                Index::drop()
                    .name("outbox_messages_failed_at_index")
                    .table("outbox_messages")
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table("outbox_messages")
                    .drop_column("failed_at")
                    .drop_column("event_version")
                    .to_owned(),
            )
            .await
    }
}
