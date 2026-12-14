use laravel::console::{Console, command};
use laravel::prelude::*;
use laravel::time::Timestamp;
use uuid::Uuid;

/// Deliver outbox messages that are still pending, such as after a worker crash.
#[command("outbox:relay")]
async fn relay_outbox(
    /// The most messages to deliver in this run.
    #[arg(long, default_value_t = 500)]
    limit: u64,
    console: &mut Console,
) -> laravel::Result<()> {
    let delivered = infrastructure::outbox::relay(limit).await?;

    console.info(format!("Delivered {delivered} outbox message(s)."));

    Ok(())
}

/// Put outbox messages set aside after too many failed deliveries back in line.
#[command("outbox:retry")]
async fn retry_outbox(
    /// Only this message, by id; every set-aside message when omitted.
    #[arg(long)]
    id: Option<Uuid>,
    console: &mut Console,
) -> laravel::Result<()> {
    let reset = infrastructure::outbox::retry(id).await?;

    console.info(format!("Queued {reset} outbox message(s) for delivery again."));

    Ok(())
}

/// Delete delivered outbox messages, and the inbox's memory of processed ones, older than `--days`.
#[command("outbox:prune")]
async fn prune_outbox(
    /// Keep the last this many days. Keep it longer than a message can be redelivered.
    #[arg(long, default_value_t = 7)]
    days: i64,
    console: &mut Console,
) -> laravel::Result<()> {
    let before: Timestamp = laravel::now().minus(days.days()).into();
    let messages = infrastructure::outbox::prune(before).await?;
    let processed = infrastructure::inbox::prune(before).await?;

    console.info(format!(
        "Pruned {messages} outbox message(s) and {processed} inbox entr(ies)."
    ));

    Ok(())
}
