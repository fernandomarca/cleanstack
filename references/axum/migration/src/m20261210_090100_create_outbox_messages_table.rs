use sea_orm_migration::{prelude::*, schema::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table("outbox_messages")
                    .col(pk_uuid("id"))
                    .col(string_len("event_type", 64))
                    .col(uuid("aggregate_id"))
                    .col(json_binary("payload"))
                    .col(string_len_null("correlation_id", 255))
                    .col(integer("attempts").default(0))
                    .col(text_null("last_error"))
                    .col(timestamp_with_time_zone_null("published_at"))
                    .col(timestamp_with_time_zone("created_at"))
                    .col(timestamp_with_time_zone("updated_at"))
                    .to_owned(),
            )
            .await?;

        for (name, column) in [
            ("outbox_messages_aggregate_id_index", "aggregate_id"),
            ("outbox_messages_correlation_id_index", "correlation_id"),
            ("outbox_messages_published_at_index", "published_at"),
        ] {
            manager
                .create_index(
                    Index::create()
                        .name(name)
                        .table("outbox_messages")
                        .col(column)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table("outbox_messages").to_owned())
            .await
    }
}
