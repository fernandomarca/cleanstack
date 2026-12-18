//! The ambient transaction (ADR 0008): the unit of work propagates its SeaORM
//! `DatabaseTransaction` through a `task_local`, so repositories stay stateless apart from the
//! connection pool they were built with and no executor ever crosses a port. A repository call
//! joins the ambient transaction when one is running and uses its own pool otherwise, the same
//! shape the Laravel for Rust reference gets from its framework.
//!
//! Nesting is a savepoint: `begin` on a `DatabaseTransaction` shares the same connection and
//! SeaORM (through SQLx) turns it into `SAVEPOINT`, `RELEASE` on commit and `ROLLBACK TO` on
//! rollback, so a failed inner unit of work does not take the outer one down with it.
//!
//! Cancellation: dropping the future that runs the work drops the last reference to the
//! `DatabaseTransaction`, whose own `Drop` queues a rollback on the connection before it returns
//! to the pool. No transaction is left hanging; the tests in `tests/outbox.rs` prove it,
//! including cancellation while a statement is in flight.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use application::ports::{BoxFuture, Result, UnitOfWork};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, ExecResult, QueryResult, Statement,
    TransactionTrait,
};

use super::{Database, infrastructure};

tokio::task_local! {
    /// The transaction of the unit of work running on this task, if any. Repositories clone the
    /// `Arc` for the length of one call; the unit of work reclaims it to commit or roll back.
    static AMBIENT: Arc<DatabaseTransaction>;
}

tokio::task_local! {
    /// Work registered with `after_commit` by the outermost transaction running on this
    /// task: job dispatches that must wait for the commit, the way a job dispatched
    /// inside a transaction waits in the Laravel for Rust reference. A nested unit of
    /// work (a savepoint) that fails drops what it registered; a rollback drops all of
    /// it; the outermost commit runs it, oldest first.
    static AFTER_COMMIT: RefCell<Vec<Pin<Box<dyn Future<Output = ()> + Send>>>>;
}

/// Runs `work` once the outermost ambient transaction commits, or right away when no
/// transaction is running on this task. For dispatching the outbox relay job when a
/// message is recorded: dispatched inside the transaction, the job could run before the
/// commit and find nothing; dispatched after it, it always sees the message. The work
/// reports its own failures (it returns `()`): a dispatch that fails after the commit
/// is logged by the caller, and the scheduler's relay catches the message up.
pub(crate) async fn after_commit(work: impl Future<Output = ()> + Send + 'static) {
    if AFTER_COMMIT.try_with(|_| ()).is_ok() {
        AFTER_COMMIT.with(|pending| pending.borrow_mut().push(Box::pin(work)));
    } else {
        work.await;
    }
}

/// Where one adapter call runs: the ambient transaction when a unit of work is running on this
/// task, the adapter's own pool otherwise.
pub(crate) enum Executor<'a> {
    Ambient(Arc<DatabaseTransaction>),
    Pool(&'a DatabaseConnection),
}

pub(crate) fn executor(pool: &DatabaseConnection) -> Executor<'_> {
    match AMBIENT.try_with(Arc::clone) {
        Ok(transaction) => Executor::Ambient(transaction),
        Err(_) => Executor::Pool(pool),
    }
}

#[async_trait::async_trait]
impl ConnectionTrait for Executor<'_> {
    fn get_database_backend(&self) -> DbBackend {
        match self {
            Self::Ambient(transaction) => transaction.get_database_backend(),
            Self::Pool(pool) => pool.get_database_backend(),
        }
    }

    async fn execute_raw(&self, stmt: Statement) -> std::result::Result<ExecResult, DbErr> {
        match self {
            Self::Ambient(transaction) => transaction.execute_raw(stmt).await,
            Self::Pool(pool) => pool.execute_raw(stmt).await,
        }
    }

    async fn execute_unprepared(&self, sql: &str) -> std::result::Result<ExecResult, DbErr> {
        match self {
            Self::Ambient(transaction) => transaction.execute_unprepared(sql).await,
            Self::Pool(pool) => pool.execute_unprepared(sql).await,
        }
    }

    async fn query_one_raw(&self, stmt: Statement) -> std::result::Result<Option<QueryResult>, DbErr> {
        match self {
            Self::Ambient(transaction) => transaction.query_one_raw(stmt).await,
            Self::Pool(pool) => pool.query_one_raw(stmt).await,
        }
    }

    async fn query_all_raw(&self, stmt: Statement) -> std::result::Result<Vec<QueryResult>, DbErr> {
        match self {
            Self::Ambient(transaction) => transaction.query_all_raw(stmt).await,
            Self::Pool(pool) => pool.query_all_raw(stmt).await,
        }
    }
}

/// Runs `work` in a transaction: a new one from `pool`, or a savepoint inside the ambient one
/// when a unit of work is already running on this task. Commits when the work succeeds and
/// rolls back when it fails, returning the work's own error either way; a failed commit is
/// reported through `map_db_err` instead of the value.
pub(crate) async fn run_in_transaction<T, E>(
    pool: &DatabaseConnection,
    work: BoxFuture<'_, std::result::Result<T, E>>,
    map_db_err: impl Fn(DbErr) -> E,
) -> std::result::Result<T, E> {
    // The outermost transaction owns the after-commit list; nested ones (savepoints)
    // only add to it and drop their additions when they fail.
    if AFTER_COMMIT.try_with(|_| ()).is_err() {
        return AFTER_COMMIT
            .scope(RefCell::new(Vec::new()), run_scoped(pool, work, map_db_err, true))
            .await;
    }
    run_scoped(pool, work, map_db_err, false).await
}

async fn run_scoped<T, E>(
    pool: &DatabaseConnection,
    work: BoxFuture<'_, std::result::Result<T, E>>,
    map_db_err: impl Fn(DbErr) -> E,
    outermost: bool,
) -> std::result::Result<T, E> {
    let registered_before = AFTER_COMMIT.with(|pending| pending.borrow().len());
    let parent = AMBIENT.try_with(Arc::clone).ok();
    let transaction = match &parent {
        Some(parent) => parent.begin().await,
        None => pool.begin().await,
    }
    .map_err(&map_db_err)?;
    let transaction = Arc::new(transaction);

    let outcome = AMBIENT.scope(Arc::clone(&transaction), work).await;

    // Every repository call clones the `Arc` only for its own duration, so once the work is
    // done this is normally the last reference and `try_unwrap` hands the transaction back for
    // its consuming commit/rollback. The yield loop only covers a call still finishing on
    // another task; a reference that never comes back is an error, and dropping it rolls back.
    let transaction = reclaim(transaction).await;

    match (outcome, transaction) {
        (Ok(value), Ok(transaction)) => {
            if let Err(error) = transaction.commit().await {
                AFTER_COMMIT.with(|pending| pending.borrow_mut().truncate(registered_before));
                return Err(map_db_err(error));
            }
            if outermost {
                // The commit is durable; now the dispatches that waited for it may go.
                let pending = AFTER_COMMIT.with(|pending| std::mem::take(&mut *pending.borrow_mut()));
                for work in pending {
                    work.await;
                }
            }
            Ok(value)
        }
        (Ok(_), Err(error)) => {
            AFTER_COMMIT.with(|pending| pending.borrow_mut().truncate(registered_before));
            Err(map_db_err(error))
        }
        (Err(error), Ok(transaction)) => {
            AFTER_COMMIT.with(|pending| pending.borrow_mut().truncate(registered_before));
            if let Err(rollback) = transaction.rollback().await {
                tracing::warn!(%rollback, "rolling back a failed unit of work also failed");
            }
            Err(error)
        }
        (Err(error), Err(_)) => {
            AFTER_COMMIT.with(|pending| pending.borrow_mut().truncate(registered_before));
            Err(error)
        }
    }
}

async fn reclaim(transaction: Arc<DatabaseTransaction>) -> std::result::Result<DatabaseTransaction, DbErr> {
    let mut transaction = transaction;
    for _ in 0..1_000 {
        match Arc::try_unwrap(transaction) {
            Ok(transaction) => return Ok(transaction),
            Err(back) => {
                transaction = back;
                tokio::task::yield_now().await;
            }
        }
    }
    Err(DbErr::Custom(
        "the ambient transaction is still in use after its unit of work finished".to_owned(),
    ))
}

/// `run_in_transaction` for infrastructure's own callers (the outbox relay, the inbox), whose
/// errors are `shared::Error` rather than the application's.
pub(crate) async fn in_transaction<T>(db: &Database, work: BoxFuture<'_, super::Result<T>>) -> super::Result<T> {
    run_in_transaction(db.pool(), work, super::Error::from).await
}

/// Wraps the work in a database transaction, ambient for every adapter the work calls.
/// Nesting one unit of work inside another runs the inner one in a savepoint.
pub struct SeaOrmUnitOfWork {
    db: Database,
}

impl SeaOrmUnitOfWork {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

impl UnitOfWork for SeaOrmUnitOfWork {
    fn run<'a, T: Send + 'a>(&'a self, work: BoxFuture<'a, Result<T>>) -> BoxFuture<'a, Result<T>> {
        Box::pin(run_in_transaction(self.db.pool(), work, infrastructure))
    }
}
