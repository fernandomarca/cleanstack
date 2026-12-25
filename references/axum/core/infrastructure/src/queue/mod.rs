//! The job queue (ADR 0008): typed jobs on `apalis` with Redis, one queue for the
//! whole application, run by the `queue:work` process. One binary, several processes:
//! the web server and the console dispatch, the worker executes, the scheduler relays
//! and prunes.
//!
//! The queue a process dispatches to is ambient, like the unit of work and the
//! correlation id beside it: the edge installs it per request, the console and the
//! worker install it for their whole run, and adapters deep in a use case dispatch
//! without a queue handle crossing every port. A process that installs none (a test
//! relaying by hand, say) dispatches nowhere and says so in the log; the outbox rows
//! themselves are never lost, and the scheduler's relay delivers them later.
//!
//! Two backends share the job types and the execution path. Redis (`QUEUE_CONNECTION=
//! redis`, `REDIS_URL`) is the real one: jobs survive restarts and any replica's
//! worker can take them. Memory (`QUEUE_CONNECTION=memory`) keeps jobs in this
//! process, for tests and single-process development; a worker in another process
//! never sees them, so it is not a deployment option.
//!
//! Retries are per job, as in the Laravel for Rust reference (`tries` and `backoff`
//! on each job there): the worker re-runs a failing job after its backoff and logs
//! the final failure. The job holds its worker slot while it waits, which is the
//! same trade the reference's queue makes at this scale; scale with more workers.

use std::collections::VecDeque;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use apalis::prelude::{BackendExt, BoxDynError, Data, Monitor, TaskSink, WorkerBuilder, WorkerBuilderExt};
use apalis_redis::{Config as RedisConfig, RedisStorage};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::Registry;
use crate::broadcast::Broadcaster;
use crate::identity::{LogUserEvent, SendWelcomeEmail};
// cleanstack:skip:start
use crate::sales::{CancelDraftsOfDepartedCustomer, LogOrderEvent};
// cleanstack:skip:end
use crate::mail::Mailer;
use crate::outbox::RelayOutbox;
use crate::shared::{self, Database, Error, Result};

/// Every job the application queues, tagged by the name the Laravel for Rust
/// reference gives it, so a queue inspected by hand reads the same on either
/// framework. Contexts own their job types; this enum is the one list a worker
/// needs. The foundation's jobs are listed by hand; a generated consumer's job is
/// listed by `cleanstack sync` between the `cleanstack:jobs:*` markers, here and in
/// each match below — don't edit between them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "job")]
pub enum Job {
    #[serde(rename = "users.send_welcome_email")]
    SendWelcomeEmail(SendWelcomeEmail),
    #[serde(rename = "identity.log_user_event")]
    LogUserEvent(LogUserEvent),
    #[serde(rename = "outbox.relay")]
    RelayOutbox(RelayOutbox),
    // cleanstack:jobs:variants:start
    // cleanstack:jobs:variants:end
    // cleanstack:skip:start
    #[serde(rename = "sales.cancel_drafts_of_departed_customer")]
    CancelDraftsOfDepartedCustomer(CancelDraftsOfDepartedCustomer),
    #[serde(rename = "sales.log_order_event")]
    LogOrderEvent(LogOrderEvent),
    // cleanstack:skip:end
}

impl Job {
    /// The job's queue name, as serialized.
    pub fn name(&self) -> &'static str {
        match self {
            Self::SendWelcomeEmail(_) => "users.send_welcome_email",
            Self::LogUserEvent(_) => "identity.log_user_event",
            Self::RelayOutbox(_) => "outbox.relay",
            // cleanstack:jobs:names:start
            // cleanstack:jobs:names:end
            // cleanstack:skip:start
            Self::CancelDraftsOfDepartedCustomer(_) => "sales.cancel_drafts_of_departed_customer",
            Self::LogOrderEvent(_) => "sales.log_order_event",
            // cleanstack:skip:end
        }
    }

    /// The correlation id the job carries, traced from the request that caused it.
    pub fn correlation_id(&self) -> Option<&str> {
        match self {
            Self::SendWelcomeEmail(job) => job.correlation_id.as_deref(),
            Self::LogUserEvent(job) => job.correlation_id.as_deref(),
            Self::RelayOutbox(job) => job.correlation_id.as_deref(),
            // cleanstack:jobs:correlation:start
            // cleanstack:jobs:correlation:end
            // cleanstack:skip:start
            Self::CancelDraftsOfDepartedCustomer(job) => job.correlation_id.as_deref(),
            Self::LogOrderEvent(job) => job.correlation_id.as_deref(),
            // cleanstack:skip:end
        }
    }

    fn set_correlation_id(&mut self, id: String) {
        match self {
            Self::SendWelcomeEmail(job) => job.correlation_id = Some(id),
            Self::LogUserEvent(job) => job.correlation_id = Some(id),
            Self::RelayOutbox(job) => job.correlation_id = Some(id),
            // cleanstack:jobs:set-correlation:start
            // cleanstack:jobs:set-correlation:end
            // cleanstack:skip:start
            Self::CancelDraftsOfDepartedCustomer(job) => job.correlation_id = Some(id),
            Self::LogOrderEvent(job) => job.correlation_id = Some(id),
            // cleanstack:skip:end
        }
    }

    /// How often the worker tries the job and how long it waits between tries: the
    /// reference's `tries` and `backoff` for the same job.
    fn policy(&self) -> (u32, &'static [Duration]) {
        const WELCOME: &[Duration] = &[Duration::from_secs(10), Duration::from_secs(60)];
        const RELAY: &[Duration] = &[Duration::from_secs(5), Duration::from_secs(60)];
        // cleanstack:skip:start
        const CONSUMER: &[Duration] = &[
            Duration::from_secs(10),
            Duration::from_secs(60),
            Duration::from_secs(300),
        ];
        // cleanstack:skip:end
        match self {
            Self::SendWelcomeEmail(_) => (3, WELCOME),
            Self::LogUserEvent(_) => (3, RELAY),
            Self::RelayOutbox(_) => (3, RELAY),
            // cleanstack:jobs:policy:start
            // cleanstack:jobs:policy:end
            // cleanstack:skip:start
            Self::CancelDraftsOfDepartedCustomer(_) => (5, CONSUMER),
            Self::LogOrderEvent(_) => (3, RELAY),
            // cleanstack:skip:end
        }
    }

    async fn handle(&self, context: &JobContext) -> Result<()> {
        match self {
            Self::SendWelcomeEmail(job) => job.handle(&context.db, &context.mailer, &context.app_name).await,
            Self::LogUserEvent(job) => job.handle().await,
            Self::RelayOutbox(job) => {
                job.handle(
                    &context.db,
                    &Registry::new(context.db.clone(), context.broadcaster.clone()),
                )
                .await
            }
            // cleanstack:jobs:handle:start
            // cleanstack:jobs:handle:end
            // cleanstack:skip:start
            Self::CancelDraftsOfDepartedCustomer(job) => job.handle(&context.db).await,
            Self::LogOrderEvent(job) => job.handle().await,
            // cleanstack:skip:end
        }
    }
}

/// What a job may reach while it runs: the database, the mailer, the application's
/// name for templates, the queue itself, so a job that records an event dispatches
/// the relay like any other writer, and the broadcaster, so the relay job's
/// delivery publishes its broadcasts from the worker's own configuration.
#[derive(Clone)]
pub struct JobContext {
    pub db: Database,
    pub mailer: Mailer,
    pub app_name: String,
    pub queue: Queue,
    pub broadcaster: Broadcaster,
}

/// A queue jobs are dispatched to: Redis through apalis, or this process's memory.
#[derive(Clone)]
pub struct Queue {
    backend: Backend,
}

#[derive(Clone)]
enum Backend {
    Redis(Box<RedisStorage<Job>>),
    Memory(MemoryQueue),
}

impl std::fmt::Debug for Queue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.backend {
            Backend::Redis(_) => formatter.write_str("Queue::Redis"),
            Backend::Memory(_) => formatter.write_str("Queue::Memory"),
        }
    }
}

impl Queue {
    /// The Redis queue named `name` (`REDIS_QUEUE`, `default` unless set) at `url`.
    /// Connecting is eager, so a wrong `REDIS_URL` fails at startup with its name on
    /// the error, not on the first dispatch.
    pub async fn redis(url: &str, name: &str) -> Result<Self> {
        let connection = apalis_redis::connect(url)
            .await
            .map_err(|error| Error::msg(format!("connecting to Redis for the queue failed: {error}")))?;
        let storage = RedisStorage::new(connection).with_config(RedisConfig::default().queue(name));
        Ok(Self {
            backend: Backend::Redis(Box::new(storage)),
        })
    }

    /// A queue in this process's memory, for tests and single-process development.
    pub fn memory() -> Self {
        Self {
            backend: Backend::Memory(MemoryQueue::default()),
        }
    }

    /// Which backend this is, for startup logs: `redis` or `memory`.
    pub fn connection(&self) -> &'static str {
        match &self.backend {
            Backend::Redis(_) => "redis",
            Backend::Memory(_) => "memory",
        }
    }

    /// Queues the job. A job without a correlation id takes the ambient one, so a
    /// dispatch deep in a request traces back to it.
    pub async fn dispatch(&self, mut job: Job) -> Result<()> {
        if job.correlation_id().is_none()
            && let Some(id) = shared::correlation_id()
        {
            job.set_correlation_id(id);
        }
        match &self.backend {
            Backend::Redis(storage) => {
                let mut storage = (**storage).clone();
                storage
                    .push(job)
                    .await
                    .map_err(|error| Error::msg(format!("queueing the job in Redis failed: {error}")))?;
                Ok(())
            }
            Backend::Memory(memory) => {
                memory.push(job);
                Ok(())
            }
        }
    }

    /// The jobs waiting in a memory queue, oldest first, without taking them: how a
    /// test asserts what a request dispatched. Empty for Redis.
    pub fn memory_jobs(&self) -> Vec<Job> {
        match &self.backend {
            Backend::Memory(memory) => memory.snapshot(),
            Backend::Redis(_) => Vec::new(),
        }
    }

    /// Takes the jobs waiting in a memory queue, oldest first, so a test can run
    /// them through `execute` itself. Empty for Redis.
    pub fn take_memory_jobs(&self) -> Vec<Job> {
        match &self.backend {
            Backend::Memory(memory) => memory.take_all(),
            Backend::Redis(_) => Vec::new(),
        }
    }
}

/// Jobs waiting in this process, with the worker's wake-up.
#[derive(Clone, Default)]
struct MemoryQueue {
    inner: Arc<MemoryInner>,
}

#[derive(Default)]
struct MemoryInner {
    jobs: Mutex<VecDeque<Job>>,
    ready: Notify,
}

impl MemoryQueue {
    fn push(&self, job: Job) {
        self.inner.jobs.lock().expect("the memory queue's lock").push_back(job);
        self.inner.ready.notify_one();
    }

    fn snapshot(&self) -> Vec<Job> {
        self.inner
            .jobs
            .lock()
            .expect("the memory queue's lock")
            .iter()
            .cloned()
            .collect()
    }

    fn take_all(&self) -> Vec<Job> {
        self.inner
            .jobs
            .lock()
            .expect("the memory queue's lock")
            .drain(..)
            .collect()
    }

    async fn next(&self) -> Job {
        loop {
            if let Some(job) = self.inner.jobs.lock().expect("the memory queue's lock").pop_front() {
                return job;
            }
            self.inner.ready.notified().await;
        }
    }
}

tokio::task_local! {
    /// The queue this task dispatches to, installed by the edge or the process.
    static QUEUE: Queue;
}

/// Runs `work` with `queue` as the ambient dispatch target.
pub async fn with_queue<T>(queue: Queue, work: impl Future<Output = T>) -> T {
    QUEUE.scope(queue, work).await
}

/// The ambient queue, when the edge or the process installed one.
pub fn current() -> Option<Queue> {
    QUEUE.try_with(Clone::clone).ok()
}

/// Dispatches to the ambient queue. With none installed the job goes nowhere and the
/// log says so: delivery inside a hand-run relay still marks its message published,
/// so this must never be silent. A queue that refuses the job is an error, so the
/// relay retries the message instead of losing the job.
pub async fn dispatch(job: Job) -> Result<()> {
    match current() {
        Some(queue) => queue.dispatch(job).await,
        None => {
            tracing::warn!(
                job = job.name(),
                "no queue installed in this process; the job was not dispatched"
            );
            Ok(())
        }
    }
}

/// Dispatches once the outermost ambient transaction commits (right away when there
/// is none): how `record` and `retry` send the relay job. A dispatch that fails
/// after the commit is logged, not raised — the write is durable, the outbox row
/// waits, and the scheduler's relay delivers it within the minute.
pub async fn dispatch_after_commit(job: Job) {
    let queue = current();
    shared::after_commit(async move {
        match queue {
            Some(queue) => {
                if let Err(error) = queue.dispatch(job.clone()).await {
                    tracing::warn!(
                        job = job.name(),
                        %error,
                        "dispatching after the commit failed; the scheduler's relay will catch up"
                    );
                }
            }
            None => {
                tracing::debug!(
                    job = job.name(),
                    "no queue installed in this process; the job was not dispatched"
                );
            }
        }
    })
    .await;
}

/// Runs one job with its retry policy, its correlation id and the queue ambient, so
/// events it records dispatch their relay and its logs trace to the request. The
/// worker calls this; tests call it to run a taken memory job directly.
pub async fn execute(job: Job, context: &JobContext) -> Result<()> {
    let (tries, backoff) = job.policy();
    let name = job.name();
    let correlation_id = job.correlation_id().map(str::to_owned);
    with_retries(name, tries, backoff, || {
        let job = job.clone();
        let context = context.clone();
        let correlation_id = correlation_id.clone();
        Box::pin(async move {
            let work = with_queue(context.queue.clone(), async { job.handle(&context).await });
            match correlation_id {
                Some(id) => shared::with_correlation_id(id, work).await,
                None => work.await,
            }
        })
    })
    .await
}

/// Tries `attempt` up to `tries` times, waiting `backoff` between tries (the last
/// wait repeats when tries outnumber it). Every failure is logged with its attempt;
/// the final one is an error log and the returned error, so a job never dies
/// quietly.
async fn with_retries<T>(
    name: &str,
    tries: u32,
    backoff: &[Duration],
    mut attempt: impl FnMut() -> application::ports::BoxFuture<'static, Result<T>>,
) -> Result<T> {
    let mut tries_left = tries.max(1);
    loop {
        match attempt().await {
            Ok(value) => return Ok(value),
            Err(error) => {
                tries_left -= 1;
                if tries_left == 0 {
                    tracing::error!(job = name, attempts = tries, %error, "job failed permanently");
                    return Err(error);
                }
                let wait = backoff
                    .get((tries - tries_left - 1) as usize)
                    .or_else(|| backoff.last())
                    .copied()
                    .unwrap_or_default();
                tracing::warn!(
                    job = name,
                    attempt = tries - tries_left,
                    tries,
                    retry_in_seconds = wait.as_secs(),
                    %error,
                    "job failed; retrying"
                );
                tokio::time::sleep(wait).await;
            }
        }
    }
}

/// The worker: takes jobs from the queue and executes them until `shutdown`
/// resolves, then finishes the job in hand and returns. On Redis this is an apalis
/// worker under its monitor, which also restarts it if it ever stops on its own; on
/// memory it is the same execution loop over this process's jobs, one at a time.
pub async fn work(
    queue: Queue,
    context: JobContext,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<()> {
    match &queue.backend {
        Backend::Redis(storage) => {
            let storage = (**storage).clone();
            let monitor = Monitor::new()
                .shutdown_timeout(Duration::from_secs(30))
                .register(move |_| {
                    WorkerBuilder::new(format!("queue-worker-{}", std::process::id()))
                        // Poll Redis every second: without a poll strategy an idle
                        // worker only wakes on its 30-second heartbeat, and a job
                        // dispatched meanwhile waits for it.
                        .backend(storage.clone().poll_with_interval(Duration::from_secs(1)))
                        .enable_tracing()
                        .data(context.clone())
                        .build(handle_job)
                });
            monitor
                .run_with_signal(async move {
                    shutdown.await;
                    Ok::<(), std::io::Error>(())
                })
                .await
                .map_err(|error| Error::msg(format!("the queue worker stopped: {error}")))
        }
        Backend::Memory(memory) => {
            let memory = memory.clone();
            tokio::pin!(shutdown);
            loop {
                tokio::select! {
                    () = &mut shutdown => return Ok(()),
                    job = memory.next() => {
                        // A failed job already logged its final failure in `execute`;
                        // the worker moves on to the next one.
                        let _ = execute(job, &context).await;
                    }
                }
            }
        }
    }
}

async fn handle_job(job: Job, context: Data<JobContext>) -> std::result::Result<(), BoxDynError> {
    execute(job, &context).await.map_err(|error| error.to_string().into())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[tokio::test]
    async fn a_failing_job_is_retried_then_reported() {
        let attempts = Arc::new(AtomicU32::new(0));
        let seen = Arc::clone(&attempts);
        let result = with_retries("test.job", 3, &[Duration::ZERO, Duration::ZERO], move || {
            let seen = Arc::clone(&seen);
            Box::pin(async move {
                seen.fetch_add(1, Ordering::SeqCst);
                Err::<(), _>(Error::msg("boom"))
            })
        })
        .await;
        assert!(result.is_err());
        assert_eq!(attempts.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_job_that_recovers_stops_retrying() {
        let attempts = Arc::new(AtomicU32::new(0));
        let seen = Arc::clone(&attempts);
        let result = with_retries("test.job", 5, &[Duration::ZERO], move || {
            let seen = Arc::clone(&seen);
            Box::pin(async move {
                if seen.fetch_add(1, Ordering::SeqCst) == 0 {
                    Err(Error::msg("boom"))
                } else {
                    Ok(())
                }
            })
        })
        .await;
        assert!(result.is_ok());
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn dispatching_without_a_queue_is_logged_not_raised() {
        // No ambient queue in this test: delivery by hand relies on this staying Ok.
        dispatch(Job::RelayOutbox(RelayOutbox { correlation_id: None }))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn the_memory_queue_hands_jobs_to_a_test_in_order() {
        let queue = Queue::memory();
        queue
            .dispatch(Job::RelayOutbox(RelayOutbox {
                correlation_id: Some("req-1".to_owned()),
            }))
            .await
            .unwrap();
        assert_eq!(queue.memory_jobs().len(), 1);
        assert_eq!(queue.memory_jobs()[0].name(), "outbox.relay");
        assert_eq!(queue.memory_jobs()[0].correlation_id(), Some("req-1"));
        assert_eq!(queue.take_memory_jobs().len(), 1);
        assert!(queue.memory_jobs().is_empty());
    }

    #[test]
    fn jobs_serialize_under_their_reference_names() {
        let job = Job::RelayOutbox(RelayOutbox { correlation_id: None });
        let json = serde_json::to_value(&job).unwrap();
        assert_eq!(json["job"], "outbox.relay");
        let back: Job = serde_json::from_value(json).unwrap();
        assert_eq!(back, job);
    }
}
