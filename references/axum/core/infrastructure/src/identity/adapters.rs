use application::identity::ports::{PasswordHasher, UserQueries, UserRepository};
use application::identity::{ListUsersQuery, UserSummary};
use application::ports::{EventPublisher, Result};
use application::{ApplicationError, Page};
use domain::identity::{Email, PasswordHash, Role, User, UserEvent, UserId, UserName};
use sea_orm::sea_query::extension::postgres::PgExpr;
use sea_orm::sea_query::{Condition, Expr, LikeExpr};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Set};

use super::model::user;
use super::{UserRegisteredV1, UserRemovedV1, UserUpdatedV1};
use crate::outbox;
use crate::shared::{self, Database, infrastructure};

/// Users in PostgreSQL through SeaORM. Stateless apart from the pool: when a unit of work is
/// running on the task, every call joins its ambient transaction instead.
#[derive(Clone)]
pub struct SeaOrmUserRepository {
    db: Database,
}

impl SeaOrmUserRepository {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

impl UserRepository for SeaOrmUserRepository {
    async fn email_exists(&self, email: &Email) -> Result<bool> {
        let found = user::Entity::find()
            .filter(user::Column::Email.eq(email.as_str()))
            .one(&shared::executor(self.db.pool()))
            .await
            .map_err(infrastructure)?;

        Ok(found.is_some())
    }

    async fn find(&self, id: UserId) -> Result<Option<User>> {
        let Some(model) = user::Entity::find_by_id(id.value())
            .one(&shared::executor(self.db.pool()))
            .await
            .map_err(infrastructure)?
        else {
            return Ok(None);
        };

        Ok(Some(to_domain(model)?))
    }

    async fn add(&self, user: &User) -> Result<()> {
        let now = shared::now_chrono();
        user::ActiveModel {
            id: Set(user.id().value()),
            name: Set(user.name().as_str().to_owned()),
            email: Set(user.email().as_str().to_owned()),
            email_verified_at: Set(None),
            password: Set(user.password().as_str().to_owned()),
            role: Set(user.role().as_str().to_owned()),
            remember_token: Set(None),
            api_token: Set(None),
            version: Set(1),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(&shared::executor(self.db.pool()))
        .await
        .map_err(infrastructure)?;

        Ok(())
    }

    async fn save(&self, user: &User) -> Result<u64> {
        let stored = user.version() as i64;
        let updated = user::Entity::update_many()
            .col_expr(user::Column::Name, Expr::value(user.name().as_str()))
            .col_expr(user::Column::Email, Expr::value(user.email().as_str()))
            .col_expr(user::Column::Role, Expr::value(user.role().as_str()))
            .col_expr(user::Column::Version, Expr::value(stored + 1))
            .col_expr(user::Column::UpdatedAt, Expr::value(shared::now_chrono()))
            .filter(user::Column::Id.eq(user.id().value()))
            .filter(user::Column::Version.eq(stored))
            .exec(&shared::executor(self.db.pool()))
            .await
            .map_err(infrastructure)?;

        if updated.rows_affected == 0 {
            let exists = user::Entity::find_by_id(user.id().value())
                .one(&shared::executor(self.db.pool()))
                .await
                .map_err(infrastructure)?
                .is_some();

            return Err(if exists {
                ApplicationError::Conflict
            } else {
                ApplicationError::NotFound
            });
        }

        Ok(user.version() + 1)
    }

    async fn remove(&self, user: &User) -> Result<()> {
        user::Entity::delete_by_id(user.id().value())
            .exec(&shared::executor(self.db.pool()))
            .await
            .map_err(infrastructure)?;

        Ok(())
    }
}

#[derive(Clone)]
pub struct SeaOrmUserQueries {
    db: Database,
}

impl SeaOrmUserQueries {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

impl UserQueries for SeaOrmUserQueries {
    async fn search(&self, query: &ListUsersQuery) -> Result<Page<UserSummary>> {
        let (page, per_page) = Page::<UserSummary>::bounds(query.page, query.per_page);

        let mut select = user::Entity::find();
        if let Some(term) = query.search.as_deref() {
            // Case-insensitive substring on name or email, the term's own wildcards escaped.
            let escaped: String = term
                .chars()
                .flat_map(|character| match character {
                    '\\' | '%' | '_' => vec!['\\', character],
                    _ => vec![character],
                })
                .collect();
            let pattern = format!("%{escaped}%");
            // No explicit ESCAPE: PostgreSQL's default LIKE escape is the backslash
            // the term was escaped with above.
            let pattern = LikeExpr::new(pattern);
            select = select.filter(
                Condition::any()
                    .add(Expr::col(user::Column::Name).ilike(pattern.clone()))
                    .add(Expr::col(user::Column::Email).ilike(pattern)),
            );
        }

        let executor = shared::executor(self.db.pool());
        let paginator = select
            .order_by_asc(user::Column::Name)
            .order_by_asc(user::Column::Id)
            .paginate(&executor, per_page);
        let total = paginator.num_items().await.map_err(infrastructure)?;
        let items = paginator
            .fetch_page(page - 1)
            .await
            .map_err(infrastructure)?
            .into_iter()
            .map(|user| UserSummary {
                id: user.id,
                name: user.name,
                email: user.email,
                role: user.role,
                created_at: shared::from_chrono(user.created_at),
            })
            .collect();

        Ok(Page {
            items,
            total,
            per_page,
            current_page: page,
        })
    }
}

/// Argon2id password hashing, the algorithm the Laravel for Rust reference's hasher uses.
/// Hashing is slow on purpose, so it runs on a blocking thread, never on the async runtime's.
pub struct Argon2PasswordHasher;

impl Argon2PasswordHasher {
    /// Whether `plain` matches a stored hash, for sign-in. A hash this hasher cannot read
    /// (another algorithm's, a corrupt row) simply does not match.
    pub async fn check(&self, plain: &str, hash: &PasswordHash) -> bool {
        let plain = plain.to_owned();
        let hash = hash.as_str().to_owned();
        tokio::task::spawn_blocking(move || {
            use argon2::password_hash::{PasswordVerifier, phc::PasswordHash as PhcHash};

            let Ok(parsed) = PhcHash::new(&hash) else {
                return false;
            };
            argon2::Argon2::default()
                .verify_password(plain.as_bytes(), &parsed)
                .is_ok()
        })
        .await
        .unwrap_or(false)
    }
}

impl PasswordHasher for Argon2PasswordHasher {
    async fn hash(&self, plain: &str) -> Result<PasswordHash> {
        let plain = plain.to_owned();
        let hashed = tokio::task::spawn_blocking(move || {
            use argon2::password_hash::PasswordHasher as _;

            argon2::Argon2::default()
                .hash_password(plain.as_bytes())
                .map(|hash| hash.to_string())
        })
        .await
        .map_err(|error| infrastructure(shared::Error::msg(error.to_string())))?
        .map_err(|error| infrastructure(shared::Error::msg(error.to_string())))?;

        Ok(PasswordHash::new(hashed))
    }
}

/// Stores user events in the outbox, inside the use case's transaction.
#[derive(Clone)]
pub struct OutboxUserEvents {
    db: Database,
}

impl OutboxUserEvents {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

impl EventPublisher<UserEvent> for OutboxUserEvents {
    async fn publish(&self, events: Vec<UserEvent>) -> Result<()> {
        for event in events {
            match event {
                UserEvent::Registered { user_id, by } => {
                    outbox::record(
                        &self.db,
                        &UserRegisteredV1 {
                            user_id: user_id.value(),
                            by: by.value(),
                        },
                    )
                    .await
                }
                UserEvent::Updated { user_id, by } => {
                    outbox::record(
                        &self.db,
                        &UserUpdatedV1 {
                            user_id: user_id.value(),
                            by: by.value(),
                        },
                    )
                    .await
                }
                UserEvent::Removed { user_id, by } => {
                    outbox::record(
                        &self.db,
                        &UserRemovedV1 {
                            user_id: user_id.value(),
                            by: by.value(),
                        },
                    )
                    .await
                }
            }
            .map_err(infrastructure)?;
        }

        Ok(())
    }
}

fn to_domain(model: user::Model) -> Result<User> {
    Ok(User::restore(
        UserId::new(model.id),
        UserName::parse(&model.name)?,
        Email::parse(&model.email)?,
        PasswordHash::new(model.password),
        Role::parse(&model.role)?,
        model.version as u64,
    ))
}

#[cfg(test)]
mod tests {
    use application::identity::ports::PasswordHasher;

    use super::Argon2PasswordHasher;
    use domain::identity::PasswordHash;

    #[tokio::test]
    async fn hashes_are_argon2id_and_check_against_the_plain_password() {
        let hasher = Argon2PasswordHasher;
        let hash = hasher.hash("a-secure-password-123").await.unwrap();

        assert!(hash.as_str().starts_with("$argon2id$"), "{}", hash.as_str());
        assert!(hasher.check("a-secure-password-123", &hash).await);
        assert!(!hasher.check("another-password", &hash).await);
        assert!(
            !hasher
                .check("a-secure-password-123", &PasswordHash::new("not-a-hash".into()))
                .await,
            "an unreadable hash matches nothing"
        );
    }
}
