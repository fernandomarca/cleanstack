//! Identity adapters: the `users` table, password hashing, authentication lookups for
//! the edge, delivery of user events, and the jobs delivery dispatches.

mod adapters;
mod auth;
mod delivery;
mod events;
mod integration;
mod jobs;
mod listeners;
mod model;
mod seed;

pub use adapters::{Argon2PasswordHasher, OutboxUserEvents, SeaOrmUserQueries, SeaOrmUserRepository};
pub use auth::SeaOrmApiTokens;
pub(crate) use delivery::deliver;
pub use events::{UserCreated, UserRemoved, UserUpdated};
pub use integration::{UserRegisteredV1, UserRemovedV1, UserUpdatedV1};
pub use jobs::SendWelcomeEmail;
pub use listeners::{LogUserEvent, UserEvent};
pub use model::UserModel;
pub use seed::seed_user_if_absent;
