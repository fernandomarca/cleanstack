use sea_orm_migration::{prelude::*, schema::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table("inbox_messages")
                    .col(string_len("consumer", 64))
                    .col(uuid("message_id"))
                    .col(timestamp_with_time_zone("processed_at"))
                    .primary_key(
                        Index::create()
                            .name("inbox_messages_pkey")
                            .col("consumer")
                            .col("message_id"),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("inbox_messages_processed_at_index")
                    .table("inbox_messages")
                    .col("processed_at")
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table("inbox_messages").to_owned())
            .await
    }
}
