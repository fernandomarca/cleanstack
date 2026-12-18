//! Seeding users for local development, behind the console's `db:seed`. The seeder in
//! `database/seeders/` decides who exists; this is the insert that keeps SeaORM inside
//! the crate. Seeding is idempotent by email, so `db:seed` can run again without
//! failing on the unique index or duplicating the demo users — the reference's
//! factory seeder makes fresh random users each run instead.

use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use uuid::Uuid;

use super::model::user;
use crate::shared::{self, Database, Result};

/// Inserts the user unless the email is already taken; returns whether it inserted.
/// The seeded user is verified and carries no token: `user:token` issues one.
pub async fn seed_user_if_absent(
    db: &Database,
    name: &str,
    email: &str,
    role: &str,
    password_hash: &str,
) -> Result<bool> {
    let existing = user::Entity::find()
        .filter(user::Column::Email.eq(email))
        .one(&shared::executor(db.pool()))
        .await?;
    if existing.is_some() {
        return Ok(false);
    }

    let now = shared::now_chrono();
    user::ActiveModel {
        id: Set(Uuid::now_v7()),
        name: Set(name.to_owned()),
        email: Set(email.to_owned()),
        email_verified_at: Set(Some(now)),
        password: Set(password_hash.to_owned()),
        role: Set(role.to_owned()),
        remember_token: Set(None),
        api_token: Set(None),
        version: Set(1),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&shared::executor(db.pool()))
    .await?;
    Ok(true)
}
