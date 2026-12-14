use application::ApplicationError;
use application::ports::{BoxFuture, Clock, EventPublisher, IdGenerator, Result, UnitOfWork};
use laravel::time::Timestamp;
use laravel::{db, str};
use uuid::Uuid;

/// Carries a framework error through the core so the HTTP edge can recover it intact...
#[derive(Debug)]
pub struct LaravelFailure(pub laravel::Error);

impl std::fmt::Display for LaravelFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, formatter)
    }
}

impl std::error::Error for LaravelFailure {}

pub(crate) fn infrastructure(error: laravel::Error) -> ApplicationError {
    ApplicationError::infrastructure(LaravelFailure(error))
}

/// Wraps the work in a database transaction. The framework also holds back jobs, broadcasts and
/// event listeners dispatched inside it until the commit, and drops them on rollback.
pub struct LaravelUnitOfWork;

impl UnitOfWork for LaravelUnitOfWork {
    fn run<'a, T: Send + 'a>(&'a self, work: BoxFuture<'a, Result<T>>) -> BoxFuture<'a, Result<T>> {
        Box::pin(async move {
            let mut outcome = None;

            let committed = db::transaction(async |_transaction| match work.await {
                Ok(value) => {
                    outcome = Some(Ok(value));
                    Ok(())
                }
                Err(error) => {
                    outcome = Some(Err(error));
                    Err(laravel::Error::msg("the unit of work failed and was rolled back"))
                }
            })
            .await;

            match (outcome, committed) {
                (Some(Err(error)), _) => Err(error),
                (Some(Ok(value)), Ok(())) => Ok(value),
                (_, Err(error)) => Err(infrastructure(error)),
                (None, Ok(())) => unreachable!("a committed transaction always ran its work"),
            }
        })
    }
}

/// The framework's clock, which tests control with `app.travel(...)`.
pub struct LaravelClock;

impl Clock for LaravelClock {
    fn now(&self) -> Timestamp {
        laravel::now().into()
    }
}

/// Time-ordered UUIDv7 identities, friendly to database indexes.
pub struct LaravelIdGenerator;

impl IdGenerator for LaravelIdGenerator {
    fn next(&self) -> Uuid {
        str::uuid7()
    }
}

/// Turns a use case's error back into a framework error, for jobs and commands that run use
/// cases. Infrastructure failures come back intact.
pub fn into_laravel(error: ApplicationError) -> laravel::Error {
    if let ApplicationError::Infrastructure(source) = error {
        return match source.downcast::<LaravelFailure>() {
            Ok(failure) => failure.0,
            Err(other) => laravel::Error::msg(other.to_string()),
        };
    }

    laravel::Error::msg(format!("{} ({})", error, error.code()))
}

/// Drops every event: for aggregates whose events nobody needs yet. The use case still publishes
/// through its `EventPublisher` port, so switching to an outbox publisher later changes only the
/// composition.
pub struct DiscardEvents;

impl<E: Send + 'static> EventPublisher<E> for DiscardEvents {
    async fn publish(&self, _events: Vec<E>) -> Result<()> {
        Ok(())
    }
}
