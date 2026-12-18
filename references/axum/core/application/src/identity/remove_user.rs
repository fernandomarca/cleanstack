use domain::identity::{UserEvent, UserId};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::ports::UserRepository;
use crate::ports::{EventPublisher, UnitOfWork};
use crate::{Actor, ApplicationError};

pub struct RemoveUserCommand {
    pub user_id: Uuid,
    /// The version the client last saw; `None` skips the check.
    pub expected_version: Option<u64>,
}

/// The user just removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct RemoveUserOutput {
    pub id: Uuid,
    pub name: String,
}

pub struct RemoveUser<R, P, U> {
    users: R,
    events: P,
    transaction: U,
}

impl<R: UserRepository, P: EventPublisher<UserEvent>, U: UnitOfWork> RemoveUser<R, P, U> {
    pub fn new(users: R, events: P, transaction: U) -> Self {
        Self {
            users,
            events,
            transaction,
        }
    }

    #[tracing::instrument(name = "identity.remove_user", skip_all, fields(actor = %actor.id, user = %command.user_id), err(Display))]
    pub async fn execute(
        &self,
        actor: &Actor,
        command: RemoveUserCommand,
    ) -> Result<RemoveUserOutput, ApplicationError> {
        actor.require_admin()?;

        self.transaction
            .run(Box::pin(async move {
                let mut user = self
                    .users
                    .find(UserId::new(command.user_id))
                    .await?
                    .ok_or(ApplicationError::NotFound)?;
                if command
                    .expected_version
                    .is_some_and(|expected| expected != user.version())
                {
                    return Err(ApplicationError::Conflict);
                }

                user.remove(UserId::new(actor.id))?;

                self.users.remove(&user).await?;
                self.events.publish(user.pull_events()).await?;

                Ok(RemoveUserOutput {
                    id: command.user_id,
                    name: user.name().as_str().to_owned(),
                })
            }))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{InMemoryUsers, InlineTransaction, RecordedEvents, admin, member};

    fn remove(
        users: &InMemoryUsers,
        events: &RecordedEvents<UserEvent>,
    ) -> RemoveUser<InMemoryUsers, RecordedEvents<UserEvent>, InlineTransaction> {
        RemoveUser::new(users.clone(), events.clone(), InlineTransaction::default())
    }

    #[tokio::test]
    async fn it_removes_the_user_and_publishes_the_removal() {
        let users = InMemoryUsers::with_users(&["Alice"]);
        let events = RecordedEvents::default();
        let alice = users.ids()[0];

        let output = remove(&users, &events)
            .execute(
                &admin(),
                RemoveUserCommand {
                    user_id: alice,
                    expected_version: None,
                },
            )
            .await
            .unwrap();

        assert_eq!(
            output,
            RemoveUserOutput {
                id: alice,
                name: "Alice".into()
            }
        );
        assert_eq!(users.count(), 0);
        assert_eq!(
            events.all(),
            [UserEvent::Removed {
                user_id: UserId::new(alice),
                by: UserId::new(admin().id)
            }]
        );
    }

    #[tokio::test]
    async fn only_admins_remove_users() {
        let users = InMemoryUsers::with_users(&["Alice"]);

        let result = remove(&users, &RecordedEvents::default())
            .execute(
                &member(),
                RemoveUserCommand {
                    user_id: users.ids()[0],
                    expected_version: None,
                },
            )
            .await;

        assert!(matches!(result, Err(ApplicationError::Forbidden)));
        assert_eq!(users.count(), 1);
    }

    #[tokio::test]
    async fn admins_cannot_remove_themselves() {
        let users = InMemoryUsers::with_users(&["Alice"]);
        let alice = users.ids()[0];
        let actor = Actor {
            id: alice,
            is_admin: true,
        };

        let result = remove(&users, &RecordedEvents::default())
            .execute(
                &actor,
                RemoveUserCommand {
                    user_id: alice,
                    expected_version: None,
                },
            )
            .await;

        assert_eq!(result.unwrap_err().code(), "identity.cannot_remove_self");
        assert_eq!(users.count(), 1);
    }

    #[tokio::test]
    async fn a_missing_user_is_not_found() {
        let result = remove(&InMemoryUsers::default(), &RecordedEvents::default())
            .execute(
                &admin(),
                RemoveUserCommand {
                    user_id: Uuid::from_u128(99),
                    expected_version: None,
                },
            )
            .await;

        assert!(matches!(result, Err(ApplicationError::NotFound)));
    }
}
