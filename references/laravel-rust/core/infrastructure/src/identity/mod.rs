//! Identity adapters: the `users` table, password hashing, and delivery of user events.

mod adapters;
mod delivery;
mod events;
mod integration;
mod jobs;
mod listeners;
mod model;

pub use adapters::{LaravelPasswordHasher, LaravelUserQueries, LaravelUserRepository, OutboxUserEvents};
pub(crate) use delivery::deliver;
pub use events::{UserCreated, UserRemoved, UserUpdated};
pub use integration::{UserRegisteredV1, UserRemovedV1, UserUpdatedV1};
pub use jobs::SendWelcomeEmail;
pub use listeners::{log_user_created, log_user_removed, log_user_updated};
pub use model::{UserFactory, UserModel};
