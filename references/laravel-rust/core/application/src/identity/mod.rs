//! Identity use cases: registering, showing, listing, updating and removing users.

mod get_user;
mod list_users;
pub mod ports;
mod register_user;
mod remove_user;
mod update_user;
#[cfg(any(test, feature = "testing"))]
pub mod user_fakes;

pub use get_user::{GetUser, GetUserQuery, UserOutput};
pub use list_users::{ListUsers, ListUsersQuery, UserSummary};
pub use register_user::{RegisterUser, RegisterUserCommand};
pub use remove_user::{RemoveUser, RemoveUserCommand, RemoveUserOutput};
pub use update_user::{UpdateUser, UpdateUserCommand};
