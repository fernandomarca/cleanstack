//! Composition of the identity context's use cases.

use application::identity::{GetUser, ListUsers, RegisterUser, RemoveUser, UpdateUser};
use infrastructure::identity::{LaravelPasswordHasher, LaravelUserQueries, LaravelUserRepository, OutboxUserEvents};
use infrastructure::shared::{LaravelIdGenerator, LaravelUnitOfWork};

use super::Transaction;

type Users = LaravelUserRepository;

pub fn register_user() -> RegisterUser<Users, LaravelPasswordHasher, LaravelIdGenerator, OutboxUserEvents, Transaction>
{
    RegisterUser::new(
        LaravelUserRepository,
        LaravelPasswordHasher,
        LaravelIdGenerator,
        OutboxUserEvents,
        LaravelUnitOfWork,
    )
}

pub fn remove_user() -> RemoveUser<Users, OutboxUserEvents, Transaction> {
    RemoveUser::new(LaravelUserRepository, OutboxUserEvents, LaravelUnitOfWork)
}

pub fn list_users() -> ListUsers<LaravelUserQueries> {
    ListUsers::new(LaravelUserQueries)
}

pub fn get_user() -> GetUser<Users> {
    GetUser::new(LaravelUserRepository)
}

pub fn update_user() -> UpdateUser<Users, OutboxUserEvents, Transaction> {
    UpdateUser::new(LaravelUserRepository, OutboxUserEvents, LaravelUnitOfWork)
}
