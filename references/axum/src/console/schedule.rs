//! The scheduler (`schedule:work`): `outbox:relay` every minute and `outbox:prune`
//! daily at midnight, the cadence the Laravel for Rust reference schedules. A small
//! loop of our own instead of a cron crate: the agenda is two tasks, and `due` is a
//! pure function of the clock, so the cadence is tested without waiting a minute.
//!
//! Running more than one scheduler is safe, if wasteful: the relay locks its rows
//! with `SKIP LOCKED`, so concurrent relays never deliver the same message twice,
//! and pruning the same rows twice deletes them once. One scheduler per deployment
//! is still the recommendation, as in the reference.

use std::future::Future;
use std::time::Duration;

use infrastructure::Registry;
use infrastructure::broadcast::Broadcaster;
use infrastructure::queue::{Queue, with_queue};
use infrastructure::shared::{Database, Result, with_correlation_id};
use infrastructure::{inbox, outbox};
use jiff::civil::Date;
use jiff::{Timestamp, ZonedDateTime};
use uuid::Uuid;

/// One scheduled run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    /// Deliver pending outbox messages: every minute, and once at startup so a
    /// restarted scheduler catches up immediately instead of at the next boundary.
    Relay,
    /// Delete delivered outbox messages and inbox entries older than seven days:
    /// daily, in the first minute after local midnight.
    Prune,
}

/// The agenda's memory: what already ran, so each task fires once per period.
#[derive(Debug, Default)]
pub struct Schedule {
    last_relay_minute: Option<i64>,
    last_prune_date: Option<Date>,
}

impl Schedule {
    pub fn new() -> Self {
        Self::default()
    }

    /// The tasks due at `now`, recording them as run. Pure but for the memory it
    /// keeps: the loop calls it with the real clock, the tests with fixed ones.
    pub fn due(&mut self, now: &ZonedDateTime) -> Vec<Task> {
        let mut due = Vec::new();

        let minute = now.timestamp().as_second().div_euclid(60);
        if self.last_relay_minute != Some(minute) {
            self.last_relay_minute = Some(minute);
            due.push(Task::Relay);
        }

        let date = now.date();
        match self.last_prune_date {
            // The first tick of a process prunes only in the minute after midnight:
            // starting at noon must not prune early, and a prune missed while the
            // scheduler was down is caught by the next midnight — the seven-day
            // retention makes a day's delay harmless.
            None => {
                self.last_prune_date = Some(date);
                if now.time().hour() == 0 && now.time().minute() == 0 {
                    due.push(Task::Prune);
                }
            }
            Some(last) if last < date => {
                self.last_prune_date = Some(date);
                due.push(Task::Prune);
            }
            Some(_) => {}
        }

        due
    }
}

/// Runs one scheduled task and says what it did, in the console commands' words.
/// The queue is ambient while it runs, so delivery dispatches its jobs and
/// publishes its broadcasts through `broadcaster`, and the run carries a fresh
/// correlation id into the jobs and events it causes.
pub async fn run_task(db: &Database, queue: &Queue, broadcaster: &Broadcaster, task: Task) -> Result<String> {
    let correlation_id = Uuid::now_v7().to_string();
    with_queue(
        queue.clone(),
        with_correlation_id(correlation_id, async {
            match task {
                Task::Relay => {
                    let delivered = outbox::relay(db, 500, &Registry::new(db.clone(), broadcaster.clone())).await?;
                    Ok(format!("Delivered {delivered} outbox message(s)."))
                }
                Task::Prune => {
                    let before = Timestamp::from_second(Timestamp::now().as_second() - 7 * 24 * 3600)
                        .expect("seven days ago is a valid timestamp");
                    let messages = outbox::prune(db, before).await?;
                    let processed = inbox::prune(db, before).await?;
                    Ok(format!(
                        "Pruned {messages} outbox message(s) and {processed} inbox entr(ies)."
                    ))
                }
            }
        }),
    )
    .await
}

/// The `schedule:work` loop: tick every second, run what is due, log what ran and
/// what failed, and return when `shutdown` resolves. A failed task is logged and
/// the loop carries on: the next minute's relay is its retry.
pub async fn work(db: Database, queue: Queue, broadcaster: Broadcaster, shutdown: impl Future<Output = ()> + Send) {
    let mut schedule = Schedule::new();
    tokio::pin!(shutdown);
    tracing::info!(
        broadcast = broadcaster.connection(),
        "scheduler started: outbox:relay every minute, outbox:prune daily"
    );
    loop {
        for task in schedule.due(&ZonedDateTime::now()) {
            match run_task(&db, &queue, &broadcaster, task).await {
                Ok(report) => tracing::info!(task = ?task, "{report}"),
                Err(error) => tracing::error!(task = ?task, %error, "scheduled task failed"),
            }
        }
        tokio::select! {
            () = &mut shutdown => {
                tracing::info!("scheduler stopped");
                return;
            }
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> ZonedDateTime {
        text.parse().unwrap()
    }

    #[test]
    fn the_relay_runs_at_startup_and_every_minute_after() {
        let mut schedule = Schedule::new();
        assert_eq!(
            schedule.due(&at("2026-12-17T10:00:30[America/Sao_Paulo]")),
            [Task::Relay]
        );
        assert!(schedule.due(&at("2026-12-17T10:00:45[America/Sao_Paulo]")).is_empty());
        assert_eq!(
            schedule.due(&at("2026-12-17T10:01:00[America/Sao_Paulo]")),
            [Task::Relay]
        );
        assert_eq!(
            schedule.due(&at("2026-12-17T10:02:00[America/Sao_Paulo]")),
            [Task::Relay]
        );
    }

    #[test]
    fn the_prune_runs_daily_after_midnight_not_at_a_noon_startup() {
        let mut schedule = Schedule::new();
        assert_eq!(
            schedule.due(&at("2026-12-17T12:00:00[America/Sao_Paulo]")),
            [Task::Relay]
        );
        assert_eq!(
            schedule.due(&at("2026-12-17T23:59:00[America/Sao_Paulo]")),
            [Task::Relay]
        );
        assert_eq!(
            schedule.due(&at("2026-12-18T00:00:00[America/Sao_Paulo]")),
            [Task::Relay, Task::Prune]
        );
        assert_eq!(
            schedule.due(&at("2026-12-18T00:01:00[America/Sao_Paulo]")),
            [Task::Relay]
        );
        assert_eq!(
            schedule.due(&at("2026-12-19T00:00:30[America/Sao_Paulo]")),
            [Task::Relay, Task::Prune]
        );
    }

    #[test]
    fn a_scheduler_starting_in_the_midnight_minute_prunes() {
        let mut schedule = Schedule::new();
        assert_eq!(
            schedule.due(&at("2026-12-18T00:00:10[America/Sao_Paulo]")),
            [Task::Relay, Task::Prune]
        );
    }
}
