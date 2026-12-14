//! Ports every bounded context shares. Each context declares its own in `<context>::ports`.

use std::future::Future;
use std::pin::Pin;

use jiff::Timestamp;
use uuid::Uuid;

use crate::ApplicationError;

pub type Result<T> = std::result::Result<T, ApplicationError>;

/// A type-erased future, so work borrowing the use case can cross the `UnitOfWork` port and
/// still be `Send` for the framework's handlers.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Runs `work` atomically: if it fails, every write it made is rolled back.
pub trait UnitOfWork: Send + Sync {
    fn run<'a, T: Send + 'a>(&'a self, work: BoxFuture<'a, Result<T>>) -> BoxFuture<'a, Result<T>>;
}

/// The current time, injected so use cases and their tests stay deterministic.
pub trait Clock: Send + Sync {
    fn now(&self) -> Timestamp;
}

/// New aggregate identities, chosen before the aggregate is stored.
pub trait IdGenerator: Send + Sync {
    fn next(&self) -> Uuid;
}

/// Hands domain events to the outside world. Called inside the unit of work, so an adapter can
/// store them with the aggregate (an outbox) and deliver them after the commit.
pub trait EventPublisher<E: Send + 'static>: Send + Sync {
    fn publish(&self, events: Vec<E>) -> impl Future<Output = Result<()>> + Send;
}
