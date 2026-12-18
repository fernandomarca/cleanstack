//! Identity: who the users are and what they may do.

mod user;

pub use user::{Email, PasswordHash, Role, User, UserError, UserEvent, UserId, UserName};
