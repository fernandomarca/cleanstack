//! The inbox: makes consumers of outbox messages idempotent. The outbox and the queue deliver
//! "at least once", so a consumer may see the same message twice; the inbox remembers which
//! `(consumer, message)` pairs already ran and skips them.

use application::ports::BoxFuture;
use jiff::Timestamp;
use sea_orm::{ColumnTrait, ConnectionTrait, DbBackend, EntityTrait, QueryFilter, Statement, Value};
use uuid::Uuid;

use crate::shared::{self, Database, Result};

pub mod entity {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "inbox_messages")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false, column_type = "String(StringLen::N(64))")]
        pub consumer: String,
        #[sea_orm(primary_key, auto_increment = false)]
        pub message_id: Uuid,
        #[sea_orm(column_type = "TimestampWithTimeZone")]
        pub processed_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// Runs `work` unless `consumer` already processed `message_id`, and returns whether it ran.
///
/// The claim and the work share one transaction (a savepoint when the caller already runs in
/// one, as the outbox relay does): if the work fails, the claim rolls back with it and a
/// retry runs it again. Writes the work makes in the database are exactly-once; side effects
/// outside it, such as an email, repeat only if the commit itself fails.
pub async fn once(db: &Database, consumer: &str, message_id: Uuid, work: BoxFuture<'_, Result<()>>) -> Result<bool> {
    shared::in_transaction(
        db,
        Box::pin(async move {
            // `INSERT ... ON CONFLICT DO NOTHING` is the claim: one statement, no race
            // between checking and inserting, and the row count says who won.
            let claimed = shared::executor(db.pool())
                .execute_raw(Statement::from_sql_and_values(
                    DbBackend::Postgres,
                    "INSERT INTO inbox_messages (consumer, message_id, processed_at) \
                     VALUES ($1, $2, $3) \
                     ON CONFLICT (consumer, message_id) DO NOTHING",
                    [
                        Value::from(consumer.to_owned()),
                        Value::from(message_id),
                        Value::from(shared::now_chrono()),
                    ],
                ))
                .await?
                .rows_affected();

            if claimed == 0 {
                tracing::info!(consumer, message = %message_id, "message already processed; skipped");
                return Ok(false);
            }

            work.await?;
            Ok(true)
        }),
    )
    .await
}

/// Forgets the messages processed before `before`. Keep them longer than a message can be
/// redelivered. Returns how many were deleted.
pub async fn prune(db: &Database, before: Timestamp) -> Result<u64> {
    let result = entity::Entity::delete_many()
        .filter(entity::Column::ProcessedAt.lt(shared::to_chrono(before)))
        .exec(&shared::executor(db.pool()))
        .await?;
    Ok(result.rows_affected)
}
