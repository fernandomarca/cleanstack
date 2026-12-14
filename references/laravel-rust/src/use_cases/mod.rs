//! Composition root: wires each core use case to the framework's adapters, one module per
//! bounded context, so handlers call `use_cases::identity::register_user()`.

pub mod identity;
// cleanstack:skip:start
pub mod sales;
// cleanstack:skip:end

/// The unit of work every context's writes run in.
type Transaction = infrastructure::shared::LaravelUnitOfWork;
