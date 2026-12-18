//! In-memory fakes for the ports, and contract checks every implementation must pass.

pub mod contract;
mod fakes;

pub use crate::identity::user_fakes::{FakeHasher, InMemoryUsers};
pub use fakes::{FixedClock, InlineTransaction, RecordedEvents, SequentialIds, admin, member};
// cleanstack:skip:start
pub use fakes::{InMemoryOrders, InMemoryPrices};
// cleanstack:skip:end
