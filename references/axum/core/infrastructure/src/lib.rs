//! Adapters that implement the application's ports with SeaORM, one module per bounded
//! context, plus the transactional outbox that delivers their events, the inbox that
//! keeps their consumers idempotent, the job queue (`queue`, apalis on Redis), the
//! mailer (`mail`, lettre) and realtime broadcasting (`broadcast`, Redis pub/sub). SeaORM types, `ActiveModel` above all, stay inside this
//! crate: the edge holds a `shared::Database` and builds adapters from it.

pub mod broadcast;
pub mod identity;
pub mod inbox;
pub mod mail;
pub mod outbox;
pub mod queue;
// cleanstack:skip:start
pub mod sales;
// cleanstack:skip:end
pub mod shared;

mod registry;

pub use registry::Registry;
