//! The transactional outbox. Publishers store each integration event as a row in the same
//! transaction as the aggregate, so an event is never lost nor sent for a change that rolled back.
//! `RelayOutbox` delivers the rows after the commit; `outbox:relay` catches up on any left behind.
//! A message that keeps failing is set aside after `MAX_ATTEMPTS` until `outbox:retry`.

use laravel::db;
use laravel::model::{create, model, update};
use laravel::queue::{Queueable, job};
use laravel::time::Timestamp;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

/// Failed deliveries after which a message is set aside (`failed_at`) for an operator.
pub const MAX_ATTEMPTS: i32 = 10;

#[model(table = "outbox_messages")]
pub struct OutboxMessageModel {
    pub id: Uuid,
    pub event_type: String,
    pub event_version: i32,
    pub aggregate_id: Uuid,
    pub payload: Value,
    /// The request (or job) that recorded the event, for tracing it end to end.
    pub correlation_id: Option<String>,
    #[default]
    pub attempts: i32,
    pub last_error: Option<String>,
    pub published_at: Option<Timestamp>,
    pub failed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl OutboxMessageModel {
    /// Reads the payload as `T`: the reader's own view of this event version.
    pub fn read<T: DeserializeOwned>(&self) -> laravel::Result<T> {
        serde_json::from_value(self.payload.clone()).map_err(|error| {
            laravel::Error::msg(format!(
                "unreadable `{}` v{} payload: {error}",
                self.event_type, self.event_version
            ))
        })
    }
}

/// An event other contexts and systems may consume. Its JSON is a published contract: change it
/// only compatibly (add optional fields), or publish a new `VERSION` next to the old one.
pub trait IntegrationEvent: Serialize {
    /// `<context>.<event>`, such as `identity.user_registered`.
    const TYPE: &'static str;
    const VERSION: i32;

    fn aggregate_id(&self) -> Uuid;
}

/// Stores an event to deliver once the surrounding transaction commits.
pub async fn record<E: IntegrationEvent>(event: &E) -> laravel::Result<()> {
    let payload = serde_json::to_value(event).map_err(|error| laravel::Error::msg(error.to_string()))?;
    let correlation_id: Option<String> = laravel::context::get("correlation_id");

    create!(OutboxMessageModel {
        event_type: E::TYPE,
        event_version: E::VERSION,
        aggregate_id: event.aggregate_id(),
        payload,
        correlation_id,
        last_error: None::<String>,
        published_at: None::<Timestamp>,
        failed_at: None::<Timestamp>,
    })
    .await?;

    // A job dispatched inside a transaction waits for its commit...
    RelayOutbox {}.dispatch().await?;

    Ok(())
}

/// Delivers pending outbox messages, oldest first.
#[derive(Queueable)]
pub struct RelayOutbox {}

#[job(name = "outbox.relay", tries = 3, backoff = [5.seconds(), 1.minutes()])]
impl RelayOutbox {
    async fn handle(self) -> laravel::Result<()> {
        relay(100).await?;

        Ok(())
    }
}

/// Delivers up to `limit` pending messages and returns how many were delivered. Rows are locked
/// with `SKIP LOCKED`, so concurrent relays never deliver the same message twice.
pub async fn relay(limit: u64) -> laravel::Result<usize> {
    db::transaction(async |_transaction| {
        let messages = OutboxMessageModel::query()
            .filter(OutboxMessageModel::published_at.is_null() & OutboxMessageModel::failed_at.is_null())
            .order_by(OutboxMessageModel::created_at)
            .order_by(OutboxMessageModel::id)
            .limit(limit)
            .lock_for_update()
            .skip_locked()
            .get()
            .await?;

        let mut delivered = 0;

        for mut message in messages {
            // One savepoint per message: a failed delivery also drops the jobs and events it dispatched...
            match db::transaction(async |_savepoint| deliver(&message).await).await {
                Ok(()) => {
                    update!(message {
                        published_at: laravel::now()
                    })
                    .await?;
                    delivered += 1;
                }
                Err(error) => record_failure(message, error).await?,
            }
        }

        Ok(delivered)
    })
    .await
}

/// Puts the messages set aside after `MAX_ATTEMPTS` back in line, or only the message `id`.
/// Returns how many were reset.
pub async fn retry(id: Option<Uuid>) -> laravel::Result<u64> {
    let reset = update!(
        OutboxMessageModel::query()
            .filter(OutboxMessageModel::failed_at.is_not_null())
            .filter(id.map(|id| OutboxMessageModel::id.eq(id))) {
            attempts: 0,
            failed_at: None::<Timestamp>,
        }
    )
    .await?;

    if reset > 0 {
        RelayOutbox {}.dispatch().await?;
    }

    Ok(reset)
}

/// Deletes the messages delivered before `before`. Returns how many were deleted.
pub async fn prune(before: Timestamp) -> laravel::Result<u64> {
    OutboxMessageModel::query()
        .filter(OutboxMessageModel::published_at.lt(before))
        .delete()
        .await
}

/// Hands a message to the context that published it, then to the contexts that follow other
/// contexts' events. Both lists live in `crate::registry`, which `cleanstack sync` writes.
async fn deliver(message: &OutboxMessageModel) -> laravel::Result<()> {
    crate::registry::deliver(message).await?;

    crate::registry::consume(message).await
}

async fn record_failure(mut message: OutboxMessageModel, error: laravel::Error) -> laravel::Result<()> {
    let attempts = message.attempts + 1;

    if attempts < MAX_ATTEMPTS {
        tracing::warn!(message = %message.id, event = message.event_type, attempts, %error, "outbox delivery failed");

        return update!(message {
            attempts,
            last_error: error.to_string()
        })
        .await;
    }

    tracing::error!(message = %message.id, event = message.event_type, attempts, %error, "outbox message set aside; run `outbox:retry` once fixed");

    update!(message {
        attempts,
        last_error: error.to_string(),
        failed_at: laravel::now(),
    })
    .await
}
