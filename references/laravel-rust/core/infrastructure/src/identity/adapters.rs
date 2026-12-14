use application::ApplicationError;
use application::Page;
use application::identity::ports::{PasswordHasher, UserQueries, UserRepository};
use application::identity::{ListUsersQuery, UserSummary};
use application::ports::{EventPublisher, Result};
use domain::identity::{Email, PasswordHash, Role, User, UserEvent, UserId, UserName};
use laravel::hash;
use laravel::model::{create, update};

use super::{UserModel, UserRegisteredV1, UserRemovedV1, UserUpdatedV1};
use crate::outbox;
use crate::shared::infrastructure;

pub struct LaravelUserRepository;

impl UserRepository for LaravelUserRepository {
    async fn email_exists(&self, email: &Email) -> Result<bool> {
        let user = UserModel::first_where(UserModel::email.eq(email.as_str()))
            .await
            .map_err(infrastructure)?;

        Ok(user.is_some())
    }

    async fn find(&self, id: UserId) -> Result<Option<User>> {
        let Some(model) = UserModel::find(id.value()).await.map_err(infrastructure)? else {
            return Ok(None);
        };

        Ok(Some(to_domain(model)?))
    }

    async fn add(&self, user: &User) -> Result<()> {
        create!(UserModel {
            id: user.id().value(),
            name: user.name().as_str(),
            email: user.email().as_str(),
            password: hash::PasswordHash::from(user.password().as_str()),
            role: user.role().as_str(),
        })
        .await
        .map_err(infrastructure)?;

        Ok(())
    }

    async fn save(&self, user: &User) -> Result<u64> {
        let stored = user.version() as i64;
        let updated = update!(
            UserModel::query().filter(UserModel::id.eq(user.id().value()) & UserModel::version.eq(stored)) {
                name: user.name().as_str(),
                email: user.email().as_str(),
                role: user.role().as_str(),
                version: stored + 1,
            }
        )
        .await
        .map_err(infrastructure)?;

        if updated == 0 {
            let exists = UserModel::find(user.id().value())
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
        UserModel::destroy([user.id().value()]).await.map_err(infrastructure)?;

        Ok(())
    }
}

pub struct LaravelUserQueries;

impl UserQueries for LaravelUserQueries {
    async fn search(&self, query: &ListUsersQuery) -> Result<Page<UserSummary>> {
        let paginator = UserModel::query()
            .filter(
                query
                    .search
                    .as_deref()
                    .map(|term| UserModel::name.contains(term) | UserModel::email.contains(term)),
            )
            .order_by(UserModel::name)
            .order_by(UserModel::id)
            .paginate(query.per_page)
            .page(Some(query.page))
            .await
            .map_err(infrastructure)?;

        let total = paginator.total();
        let items = paginator
            .items()
            .iter()
            .map(|user| UserSummary {
                id: user.id,
                name: user.name.clone(),
                email: user.email.clone(),
                role: user.role.clone(),
                created_at: user.created_at,
            })
            .collect();

        Ok(Page {
            items,
            total,
            per_page: query.per_page,
            current_page: query.page,
        })
    }
}

pub struct LaravelPasswordHasher;

impl PasswordHasher for LaravelPasswordHasher {
    async fn hash(&self, plain: &str) -> Result<PasswordHash> {
        let hashed = hash::make(plain).await.map_err(infrastructure)?;

        Ok(PasswordHash::new(hashed.into()))
    }
}

/// Stores user events in the outbox, inside the use case's transaction.
pub struct OutboxUserEvents;

impl EventPublisher<UserEvent> for OutboxUserEvents {
    async fn publish(&self, events: Vec<UserEvent>) -> Result<()> {
        for event in events {
            match event {
                UserEvent::Registered { user_id, by } => {
                    outbox::record(&UserRegisteredV1 {
                        user_id: user_id.value(),
                        by: by.value(),
                    })
                    .await
                }
                UserEvent::Updated { user_id, by } => {
                    outbox::record(&UserUpdatedV1 {
                        user_id: user_id.value(),
                        by: by.value(),
                    })
                    .await
                }
                UserEvent::Removed { user_id, by } => {
                    outbox::record(&UserRemovedV1 {
                        user_id: user_id.value(),
                        by: by.value(),
                    })
                    .await
                }
            }
            .map_err(infrastructure)?;
        }

        Ok(())
    }
}

fn to_domain(model: UserModel) -> Result<User> {
    Ok(User::restore(
        UserId::new(model.id),
        UserName::parse(&model.name)?,
        Email::parse(&model.email)?,
        PasswordHash::new(model.password.into()),
        Role::parse(&model.role)?,
        model.version as u64,
    ))
}
