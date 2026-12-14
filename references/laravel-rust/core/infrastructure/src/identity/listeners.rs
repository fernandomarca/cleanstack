use laravel::event::{Event, listener};

use super::{UserCreated, UserRemoved, UserUpdated};

#[listener]
pub async fn log_user_created(event: Event<UserCreated>) {
    tracing::info!(user_id = %event.user_id, created_by = %event.created_by, "user created");
}

#[listener]
pub async fn log_user_removed(event: Event<UserRemoved>) {
    tracing::info!(user_id = %event.user_id, removed_by = %event.removed_by, "user removed");
}

#[listener]
pub async fn log_user_updated(event: Event<UserUpdated>) {
    tracing::info!(user_id = %event.user_id, updated_by = %event.updated_by, "user updated");
}
