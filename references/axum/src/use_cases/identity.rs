//! Composition of the identity context's use cases.

use application::identity::{GetUser, ListUsers, RegisterUser, RemoveUser, UpdateUser};
use infrastructure::identity::{Argon2PasswordHasher, OutboxUserEvents, SeaOrmUserQueries, SeaOrmUserRepository};
use infrastructure::shared::{Database, Uuid7IdGenerator};

use super::{Transaction, transaction};

type Users = SeaOrmUserRepository;

pub fn register_user(
    db: &Database,
) -> RegisterUser<Users, Argon2PasswordHasher, Uuid7IdGenerator, OutboxUserEvents, Transaction> {
    RegisterUser::new(
        SeaOrmUserRepository::new(db.clone()),
        Argon2PasswordHasher,
        Uuid7IdGenerator,
        OutboxUserEvents::new(db.clone()),
        transaction(db),
    )
}

pub fn remove_user(db: &Database) -> RemoveUser<Users, OutboxUserEvents, Transaction> {
    RemoveUser::new(
        SeaOrmUserRepository::new(db.clone()),
        OutboxUserEvents::new(db.clone()),
        transaction(db),
    )
}

pub fn list_users(db: &Database) -> ListUsers<SeaOrmUserQueries> {
    ListUsers::new(SeaOrmUserQueries::new(db.clone()))
}

pub fn get_user(db: &Database) -> GetUser<Users> {
    GetUser::new(SeaOrmUserRepository::new(db.clone()))
}

pub fn update_user(db: &Database) -> UpdateUser<Users, OutboxUserEvents, Transaction> {
    UpdateUser::new(
        SeaOrmUserRepository::new(db.clone()),
        OutboxUserEvents::new(db.clone()),
        transaction(db),
    )
}
