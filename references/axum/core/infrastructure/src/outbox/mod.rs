//! The transactional outbox. Publishers store each integration event as a row in the same
//! transaction as the aggregate, so an event is never lost nor sent for a change that rolled
//! back. Recording also dispatches the `RelayOutbox` job, after the commit, so delivery
//! follows the write without the request waiting for it; the scheduler's `outbox:relay`
//! every minute catches anything a lost dispatch or a crashed worker left behind. A
//! message that keeps failing is set aside after `MAX_ATTEMPTS` until `retry`.

use application::ports::BoxFuture;
use chrono::{DateTime, Utc};
use jiff::Timestamp;
use sea_orm::sea_query::Expr;
use sea_orm::{ActiveModelTrait, ColumnTrait, DbBackend, EntityTrait, QueryFilter, Set, Statement};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::queue::{self, Job};
use crate::shared::{self, Database, Error, Result};

/// Failed deliveries after which a message is set aside (`failed_at`) for an operator.
pub const MAX_ATTEMPTS: i32 = 10;

pub mod entity {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "outbox_messages")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        #[sea_orm(column_type = "String(StringLen::N(64))")]
        pub event_type: String,
        pub event_version: i32,
        pub aggregate_id: Uuid,
        #[sea_orm(column_type = "JsonBinary")]
        pub payload: serde_json::Value,
        /// The request (or job) that recorded the event, for tracing it end to end.
        pub correlation_id: Option<String>,
        pub attempts: i32,
        #[sea_orm(column_type = "Text", nullable)]
        pub last_error: Option<String>,
        #[sea_orm(column_type = "TimestampWithTimeZone", nullable)]
        pub published_at: Option<DateTimeUtc>,
        #[sea_orm(column_type = "TimestampWithTimeZone", nullable)]
        pub failed_at: Option<DateTimeUtc>,
        #[sea_orm(column_type = "TimestampWithTimeZone")]
        pub created_at: DateTimeUtc,
        #[sea_orm(column_type = "TimestampWithTimeZone")]
        pub updated_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// One stored integration event, as delivery receives it. The `ActiveModel` beside it stays
/// inside this crate; contexts read messages, they never write them.
pub use entity::Model as OutboxMessage;

impl OutboxMessage {
    /// Reads the payload as `T`: the reader's own view of this event version.
    pub fn read<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_value(self.payload.clone()).map_err(|error| {
            Error::msg(format!(
                "unreadable `{}` v{} payload: {error}",
                self.event_type, self.event_version
            ))
        })
    }
}

/// An event other contexts and systems may consume. Its JSON is a published contract: change
/// it only compatibly (add optional fields), or publish a new `VERSION` next to the old one.
pub trait IntegrationEvent: Serialize {
    /// `<context>.<event>`, such as `identity.user_registered`.
    const TYPE: &'static str;
    const VERSION: i32;

    fn aggregate_id(&self) -> Uuid;
}

/// Stores an event to deliver once the surrounding transaction commits. Called inside a unit
/// of work, the row joins its transaction through the ambient executor; called outside one,
/// it is stored on its own.
pub async fn record<E: IntegrationEvent>(db: &Database, event: &E) -> Result<()> {
    let payload = serde_json::to_value(event).map_err(|error| Error::msg(error.to_string()))?;
    let now = shared::now_chrono();

    entity::ActiveModel {
        id: Set(Uuid::now_v7()),
        event_type: Set(E::TYPE.to_owned()),
        event_version: Set(E::VERSION),
        aggregate_id: Set(event.aggregate_id()),
        payload: Set(payload),
        correlation_id: Set(shared::correlation_id()),
        attempts: Set(0),
        last_error: Set(None),
        published_at: Set(None),
        failed_at: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&shared::executor(db.pool()))
    .await?;

    // The relay job waits for the surrounding transaction's commit (or goes now, when
    // there is none): dispatched inside, it could run first and find nothing.
    queue::dispatch_after_commit(Job::RelayOutbox(RelayOutbox {
        correlation_id: shared::correlation_id(),
    }))
    .await;

    Ok(())
}

/// Delivers pending outbox messages, oldest first: the job `record` and `retry`
/// dispatch so delivery follows the write. The scheduler runs the same relay every
/// minute as the safety net.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayOutbox {
    /// The request (or job) that recorded the message being relayed, when known.
    pub correlation_id: Option<String>,
}

impl RelayOutbox {
    pub(crate) async fn handle(&self, db: &Database, delivery: &dyn Deliver) -> Result<()> {
        relay(db, 100, delivery).await?;
        Ok(())
    }
}

/// Hands one stored message to whoever delivers it: the publishing context's own delivery,
/// then the contexts that follow other contexts' events. The relay receives the dispatch
/// through this trait instead of naming contexts itself, so `crate::registry` (which
/// `cleanstack sync` writes, as in the Laravel for Rust reference) is the only place that
/// knows the whole list, and tests can relay into a recorder.
pub trait Deliver: Send + Sync {
    fn deliver<'a>(&'a self, message: &'a OutboxMessage) -> BoxFuture<'a, Result<()>>;
}

/// Delivers up to `limit` pending messages, oldest first, and returns how many were
/// delivered. The whole relay runs in one transaction and rows are locked with
/// `FOR UPDATE SKIP LOCKED` (a raw statement, on the ambient connection), so concurrent
/// relays never deliver the same message twice. Each message gets a savepoint: a failed
/// delivery rolls back its own writes, records the attempt, and the relay moves on.
pub async fn relay(db: &Database, limit: u64, delivery: &dyn Deliver) -> Result<usize> {
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);

    shared::in_transaction(
        db,
        Box::pin(async move {
            let messages = entity::Entity::find()
                .from_raw_sql(Statement::from_sql_and_values(
                    DbBackend::Postgres,
                    "SELECT id, event_type, event_version, aggregate_id, payload, \
                     correlation_id, attempts, last_error, published_at, failed_at, \
                     created_at, updated_at \
                     FROM outbox_messages \
                     WHERE published_at IS NULL AND failed_at IS NULL \
                     ORDER BY created_at, id \
                     LIMIT $1 \
                     FOR UPDATE SKIP LOCKED",
                    [limit.into()],
                ))
                .all(&shared::executor(db.pool()))
                .await?;

            let mut delivered = 0;
            for message in messages {
                // The message's correlation id scopes its delivery, so the jobs it
                // dispatches and the events they record trace back to the request.
                let attempt = match &message.correlation_id {
                    Some(id) => {
                        shared::with_correlation_id(
                            id.clone(),
                            shared::in_transaction(db, Box::pin(async { delivery.deliver(&message).await })),
                        )
                        .await
                    }
                    None => shared::in_transaction(db, Box::pin(async { delivery.deliver(&message).await })).await,
                };

                match attempt {
                    Ok(()) => {
                        let now = shared::now_chrono();
                        entity::ActiveModel {
                            id: Set(message.id),
                            published_at: Set(Some(now)),
                            updated_at: Set(now),
                            ..Default::default()
                        }
                        .update(&shared::executor(db.pool()))
                        .await?;
                        delivered += 1;
                    }
                    Err(error) => record_failure(db, message, error).await?,
                }
            }

            Ok(delivered)
        }),
    )
    .await
}

/// Puts the messages set aside after `MAX_ATTEMPTS` back in line, or only the message `id`,
/// and dispatches the relay job so they deliver without waiting for the scheduler.
/// Returns how many were reset.
pub async fn retry(db: &Database, id: Option<Uuid>) -> Result<u64> {
    let mut update = entity::Entity::update_many()
        .col_expr(entity::Column::Attempts, Expr::value(0))
        .col_expr(entity::Column::FailedAt, Expr::value(Option::<DateTime<Utc>>::None))
        .col_expr(entity::Column::UpdatedAt, Expr::value(shared::now_chrono()))
        .filter(entity::Column::FailedAt.is_not_null());
    if let Some(id) = id {
        update = update.filter(entity::Column::Id.eq(id));
    }

    let result = update.exec(&shared::executor(db.pool())).await?;
    if result.rows_affected > 0 {
        queue::dispatch_after_commit(Job::RelayOutbox(RelayOutbox {
            correlation_id: shared::correlation_id(),
        }))
        .await;
    }
    Ok(result.rows_affected)
}

/// Deletes the messages delivered before `before`. Returns how many were deleted.
pub async fn prune(db: &Database, before: Timestamp) -> Result<u64> {
    let result = entity::Entity::delete_many()
        .filter(entity::Column::PublishedAt.lt(shared::to_chrono(before)))
        .exec(&shared::executor(db.pool()))
        .await?;
    Ok(result.rows_affected)
}

async fn record_failure(db: &Database, message: OutboxMessage, error: Error) -> Result<()> {
    let attempts = message.attempts + 1;
    let now = shared::now_chrono();

    if attempts < MAX_ATTEMPTS {
        tracing::warn!(
            message = %message.id,
            event = message.event_type,
            attempts,
            %error,
            "outbox delivery failed"
        );
        entity::ActiveModel {
            id: Set(message.id),
            attempts: Set(attempts),
            last_error: Set(Some(error.to_string())),
            updated_at: Set(now),
            ..Default::default()
        }
        .update(&shared::executor(db.pool()))
        .await?;
        return Ok(());
    }

    tracing::error!(
        message = %message.id,
        event = message.event_type,
        attempts,
        %error,
        "outbox message set aside; retry it once fixed"
    );
    entity::ActiveModel {
        id: Set(message.id),
        attempts: Set(attempts),
        last_error: Set(Some(error.to_string())),
        failed_at: Set(Some(now)),
        updated_at: Set(now),
        ..Default::default()
    }
    .update(&shared::executor(db.pool()))
    .await?;
    Ok(())
}
