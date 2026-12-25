//! The outbox console commands, with the Laravel for Rust reference's names,
//! arguments and output: `outbox:relay`, `outbox:retry`, `outbox:prune`.

use infrastructure::Registry;
use infrastructure::queue::with_queue;
use infrastructure::shared::{Database, Result, with_correlation_id};
use infrastructure::{inbox, outbox};
use jiff::Timestamp;
use uuid::Uuid;

use crate::config::Config;

use super::Outcome;

/// Deliver outbox messages that are still pending, such as after a worker crash.
/// Delivery publishes its broadcasts through the broadcaster this process's
/// configuration asks for, so an event relayed by hand reaches subscribers
/// connected to the serving process over Redis pub/sub.
pub async fn relay(config: &Config, db: &Database, limit: u64) -> Outcome {
    let queue = match config.queue().await {
        Ok(queue) => queue,
        Err(error) => return Outcome::error(error),
    };
    let broadcaster = match config.broadcaster().await {
        Ok(broadcaster) => broadcaster,
        Err(error) => return Outcome::error(error),
    };
    let run = with_queue(
        queue,
        with_correlation_id(Uuid::now_v7().to_string(), async {
            outbox::relay(db, limit, &Registry::new(db.clone(), broadcaster)).await
        }),
    )
    .await;
    match run {
        Ok(delivered) => Outcome::line(format!("Delivered {delivered} outbox message(s).")),
        Err(error) => Outcome::error(error.to_string()),
    }
}

/// Put outbox messages set aside after too many failed deliveries back in line. The
/// relay job is dispatched with them, so they deliver without waiting for the
/// scheduler; when the queue itself is unreachable the reset still stands and the
/// scheduler's relay catches up, which the output says.
pub async fn retry(config: &Config, db: &Database, id: Option<Uuid>) -> Outcome {
    let queue = config.queue().await;
    let run = async {
        match &queue {
            Ok(queue) => with_queue(queue.clone(), outbox::retry(db, id)).await,
            Err(_) => outbox::retry(db, id).await,
        }
    }
    .await;
    match (run, queue) {
        (Ok(reset), Ok(_)) => Outcome::line(format!("Queued {reset} outbox message(s) for delivery again.")),
        (Ok(reset), Err(error)) => Outcome::line(format!(
            "Queued {reset} outbox message(s) for delivery again. \
             The queue is unreachable ({error}); the scheduler's relay will deliver them."
        )),
        (Err(error), _) => Outcome::error(error.to_string()),
    }
}

/// Delete delivered outbox messages, and the inbox's memory of processed ones, older
/// than `--days`.
pub async fn prune(db: &Database, days: i64) -> Outcome {
    if days < 0 {
        return Outcome::error(format!("--days must not be negative, got {days}"));
    }
    let run: Result<String> = async {
        let before = Timestamp::from_second(Timestamp::now().as_second() - days * 24 * 3600)
            .map_err(|error| infrastructure::shared::Error::msg(error.to_string()))?;
        let messages = outbox::prune(db, before).await?;
        let processed = inbox::prune(db, before).await?;
        Ok(format!(
            "Pruned {messages} outbox message(s) and {processed} inbox entr(ies)."
        ))
    }
    .await;
    match run {
        Ok(report) => Outcome::line(report),
        Err(error) => Outcome::error(error.to_string()),
    }
}
