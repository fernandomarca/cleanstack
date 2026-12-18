//! Composition root: wires each core use case to the SeaORM adapters, one module per
//! bounded context, so handlers call `use_cases::identity::register_user(&db)`. The
//! adapters are built from the application's database handle and share it, because the
//! ambient unit of work takes precedence over an adapter's own pool.

pub mod identity;
// cleanstack:skip:start
pub mod sales;
// cleanstack:skip:end

use infrastructure::shared::{Database, SeaOrmUnitOfWork};

/// The unit of work every context's writes run in.
pub type Transaction = SeaOrmUnitOfWork;

pub fn transaction(db: &Database) -> Transaction {
    SeaOrmUnitOfWork::new(db.clone())
}
