//! Authentication lookups on the `users` table for the HTTP edge: resolving a bearer
//! token's hash to its user, finding the user behind a set of credentials, and storing
//! or clearing the token hash. These are not use cases — no business rule decides them —
//! so they live beside the adapters, and SeaORM stays inside this crate.

use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use uuid::Uuid;

use super::UserModel;
use super::model::user;
use crate::shared::{self, Database, Result};

/// The edge's view of the `users` table for authentication.
#[derive(Clone)]
pub struct SeaOrmApiTokens {
    db: Database,
}

impl SeaOrmApiTokens {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// The user a bearer token belongs to, looked up by the token's hash.
    pub async fn user_by_token_hash(&self, hash: &str) -> Result<Option<UserModel>> {
        Ok(user::Entity::find()
            .filter(user::Column::ApiToken.eq(hash))
            .one(&shared::executor(self.db.pool()))
            .await?)
    }

    /// The user with this email, for checking credentials against its password hash.
    pub async fn user_by_email(&self, email: &str) -> Result<Option<UserModel>> {
        Ok(user::Entity::find()
            .filter(user::Column::Email.eq(email))
            .one(&shared::executor(self.db.pool()))
            .await?)
    }

    /// The user with this id, for resolving a session's stored user id; a removed
    /// user's session resolves to nothing and no longer authenticates.
    pub async fn user_by_id(&self, id: Uuid) -> Result<Option<UserModel>> {
        Ok(user::Entity::find_by_id(id)
            .one(&shared::executor(self.db.pool()))
            .await?)
    }

    /// Stores a token hash for the user, replacing any previous one, or clears it when
    /// `hash` is `None` (revoking). Returns whether the user still exists.
    pub async fn set_token_hash(&self, user_id: Uuid, hash: Option<&str>) -> Result<bool> {
        let updated = user::Entity::update_many()
            .col_expr(user::Column::ApiToken, Expr::value(hash))
            .filter(user::Column::Id.eq(user_id))
            .exec(&shared::executor(self.db.pool()))
            .await?;

        Ok(updated.rows_affected > 0)
    }
}
