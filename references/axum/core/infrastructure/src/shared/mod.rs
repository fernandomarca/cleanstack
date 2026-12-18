//! What every context's adapters share: the database handle, the ambient unit of work, the
//! clock, the id generator, the correlation id outbox messages carry, and the conversion
//! between infrastructure failures and the application's error type.

mod transaction;

use std::fmt;
use std::future::Future;

use application::ApplicationError;
use application::ports::{Clock, EventPublisher, IdGenerator};
use chrono::{DateTime, Utc};
use jiff::Timestamp;
use sea_orm::{ConnectionTrait, Database as SeaOrmDatabase, DatabaseConnection, DbErr};
use uuid::Uuid;

pub use transaction::SeaOrmUnitOfWork;
pub(crate) use transaction::{after_commit, executor, in_transaction};

/// A failure in the infrastructure itself: the database, or a message nobody can deliver.
/// Adapters turn it into `ApplicationError::Infrastructure` at the port; the outbox, the inbox
/// and the registry speak it directly, the way the Laravel for Rust reference speaks its
/// framework's error type in the same places.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("{0}")]
    Message(String),
}

impl Error {
    pub fn msg(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Carries an infrastructure failure through the core, opaque to it. The `Error` itself is
/// boxed, so `from_application` can recover it intact on the other side.
pub(crate) fn infrastructure<E: Into<Error>>(error: E) -> ApplicationError {
    ApplicationError::infrastructure(error.into())
}

/// Turns a use case's error back into an infrastructure error, for consumers and commands that
/// run use cases. Infrastructure failures come back intact.
pub fn from_application(error: ApplicationError) -> Error {
    if let ApplicationError::Infrastructure(source) = error {
        return match source.downcast::<Error>() {
            Ok(error) => *error,
            Err(other) => Error::msg(other.to_string()),
        };
    }

    Error::msg(format!("{} ({})", error, error.code()))
}

/// The application's database: a SeaORM connection pool behind a handle the edge can hold
/// without naming SeaORM types (ADR 0008 keeps `sea_orm` and its `ActiveModel` inside this
/// crate). Adapters are built from a clone of it; cloning is cheap, the pool is shared.
/// Every adapter of one composition must share the same `Database`, because the ambient
/// transaction (see `transaction`) takes precedence over an adapter's own pool.
#[derive(Clone)]
pub struct Database {
    pool: DatabaseConnection,
}

impl Database {
    pub async fn connect(url: &str) -> Result<Self> {
        Ok(Self {
            pool: SeaOrmDatabase::connect(url).await?,
        })
    }

    /// Whether the database answers, for the health endpoint.
    pub async fn ping(&self) -> Result<()> {
        Ok(self.pool.ping().await?)
    }

    /// The SeaORM pool itself, for the crates that legitimately speak SeaORM beside this one:
    /// `migration` runs its migrator on it. Application code builds adapters instead.
    pub fn pool(&self) -> &DatabaseConnection {
        &self.pool
    }

    /// Runs one raw statement and returns how many rows it touched, joining the ambient
    /// transaction when a unit of work is running. For console commands and tests (creating a
    /// scratch database, say); adapters use entities, and the few raw statements they need
    /// stay inside this crate.
    pub async fn execute_unprepared(&self, sql: &str) -> Result<u64> {
        let result = executor(&self.pool).execute_unprepared(sql).await?;
        Ok(result.rows_affected())
    }
}

impl fmt::Debug for Database {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Database")
    }
}

/// The system clock. Tests that need a fixed time use the application's fakes instead.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}

/// Time-ordered UUIDv7 identities, friendly to database indexes.
pub struct Uuid7IdGenerator;

impl IdGenerator for Uuid7IdGenerator {
    fn next(&self) -> Uuid {
        Uuid::now_v7()
    }
}

/// Drops every event: for aggregates whose events nobody needs yet. The use case still
/// publishes through its `EventPublisher` port, so switching to an outbox publisher later
/// changes only the composition.
pub struct DiscardEvents;

impl<E: Send + 'static> EventPublisher<E> for DiscardEvents {
    async fn publish(&self, _events: Vec<E>) -> application::ports::Result<()> {
        Ok(())
    }
}

tokio::task_local! {
    /// The request (or job) being handled on this task, recorded on outbox messages so an
    /// event can be traced back to what caused it. The HTTP edge sets it per request.
    static CORRELATION_ID: String;
}

/// Runs `work` with `id` as the correlation id outbox messages recorded inside it carry.
pub async fn with_correlation_id<T>(id: String, work: impl Future<Output = T>) -> T {
    CORRELATION_ID.scope(id, work).await
}

/// The correlation id of the work running on this task, if the edge set one.
pub fn correlation_id() -> Option<String> {
    CORRELATION_ID.try_with(Clone::clone).ok()
}

// Entities hold `chrono::DateTime<Utc>`: SeaORM 2.0 has no jiff support of its own (its
// `with-chrono` and `with-time` features are the date types it can read and write; the
// `with-jiff` support in `sea-query` underneath is not forwarded, and there is no
// `TryGetable` for `jiff::Timestamp`). The core speaks jiff, so adapters convert at their
// edge with these two functions and the columns stay `timestamptz`.

pub(crate) fn to_chrono(timestamp: Timestamp) -> DateTime<Utc> {
    let nanos = timestamp.as_nanosecond();
    let seconds = nanos.div_euclid(1_000_000_000) as i64;
    let subsec = nanos.rem_euclid(1_000_000_000) as u32;
    DateTime::from_timestamp(seconds, subsec).expect("a jiff timestamp fits in chrono")
}

pub(crate) fn from_chrono(timestamp: DateTime<Utc>) -> Timestamp {
    Timestamp::new(timestamp.timestamp(), timestamp.timestamp_subsec_nanos() as i32)
        .expect("a chrono timestamp from the database fits in jiff")
}

pub(crate) fn now_chrono() -> DateTime<Utc> {
    to_chrono(Timestamp::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_survive_the_chrono_conversion() {
        for seconds in [0, 1_800_000_000, -1, -62_167_219_200] {
            let timestamp = Timestamp::from_second(seconds).unwrap();
            assert_eq!(from_chrono(to_chrono(timestamp)), timestamp);
        }
        let precise = Timestamp::new(1_800_000_000, 123_456_789).unwrap();
        assert_eq!(from_chrono(to_chrono(precise)), precise);
    }

    #[test]
    fn ids_are_time_ordered_uuid_v7() {
        let generator = Uuid7IdGenerator;
        let first = generator.next();
        assert_eq!(first.get_version_num(), 7);
        assert!(generator.next() > first, "later ids sort after earlier ones");
    }

    #[tokio::test]
    async fn the_correlation_id_scopes_to_the_work() {
        assert_eq!(correlation_id(), None);
        let seen = with_correlation_id("req-1".to_owned(), async { correlation_id() }).await;
        assert_eq!(seen.as_deref(), Some("req-1"));
        assert_eq!(correlation_id(), None);
    }
}
