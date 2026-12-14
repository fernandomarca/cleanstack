//! The inbox: makes consumers of outbox messages idempotent. The outbox and the queue deliver
//! "at least once", so a consumer may see the same message twice; the inbox remembers which
//! `(consumer, message)` pairs already ran and skips them.

use laravel::db::{self, values};
use laravel::time::Timestamp;
use uuid::Uuid;

/// Runs `work` unless `consumer` already processed `message_id`, and returns whether it ran.
///
/// The claim and the work share one transaction: if the work fails, the claim rolls back with
/// it and a retry runs it again. Writes the work makes in the database are exactly-once; side
/// effects outside it, such as an email, repeat only if the commit itself fails.
pub async fn once<F>(consumer: &str, message_id: Uuid, work: F) -> laravel::Result<bool>
where
    F: AsyncFnOnce() -> laravel::Result<()>,
{
    let mut work = Some(work);

    db::transaction(async |_transaction| {
        let claimed = db::table("inbox_messages")
            .insert_or_ignore([values! {
                consumer: consumer,
                message_id: message_id,
                processed_at: laravel::now(),
            }])
            .await?;

        if claimed == 0 {
            tracing::info!(consumer, message = %message_id, "message already processed; skipped");
            return Ok(false);
        }

        let work = work.take().expect("a transaction runs its work once");
        work().await?;

        Ok(true)
    })
    .await
}

/// Forgets the messages processed before `before`. Keep them longer than a message can be
/// redelivered. Returns how many were deleted.
pub async fn prune(before: Timestamp) -> laravel::Result<u64> {
    db::table("inbox_messages")
        .filter(db::col("processed_at").lt(before))
        .delete()
        .await
}
