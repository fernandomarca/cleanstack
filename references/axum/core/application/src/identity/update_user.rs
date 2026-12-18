use domain::identity::{Email, Role, UserEvent, UserId, UserName};
use uuid::Uuid;

use super::UserOutput;
use super::ports::UserRepository;
use crate::ports::{EventPublisher, UnitOfWork};
use crate::{Actor, ApplicationError};

pub struct UpdateUserCommand {
    pub user_id: Uuid,
    pub name: String,
    pub email: String,
    /// `admin` or `member`.
    pub role: String,
    /// The version the client last saw; `None` skips the check.
    pub expected_version: Option<u64>,
}

pub struct UpdateUser<R, P, U> {
    users: R,
    events: P,
    transaction: U,
}

impl<R: UserRepository, P: EventPublisher<UserEvent>, U: UnitOfWork> UpdateUser<R, P, U> {
    pub fn new(users: R, events: P, transaction: U) -> Self {
        Self {
            users,
            events,
            transaction,
        }
    }

    /// Only admins change users; an email stays unique, and no admin takes away their own role.
    #[tracing::instrument(name = "identity.update_user", skip_all, fields(actor = %actor.id, user = %command.user_id), err(Display))]
    pub async fn execute(&self, actor: &Actor, command: UpdateUserCommand) -> Result<UserOutput, ApplicationError> {
        actor.require_admin()?;

        let name = UserName::parse(&command.name)?;
        let email = Email::parse(&command.email)?;
        let role = Role::parse(&command.role)?;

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
                if email != *user.email() && self.users.email_exists(&email).await? {
                    return Err(ApplicationError::EmailTaken);
                }

                user.update(name, email, role, UserId::new(actor.id))?;
                let version = self.users.save(&user).await?;
                self.events.publish(user.pull_events()).await?;

                Ok(UserOutput::new(&user, version))
            }))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{InMemoryUsers, InlineTransaction, RecordedEvents, admin, member};

    type Update = UpdateUser<InMemoryUsers, RecordedEvents<UserEvent>, InlineTransaction>;

    fn update(users: &InMemoryUsers, events: &RecordedEvents<UserEvent>) -> Update {
        UpdateUser::new(users.clone(), events.clone(), InlineTransaction::default())
    }

    fn command(user_id: Uuid, email: &str, role: &str, expected_version: Option<u64>) -> UpdateUserCommand {
        UpdateUserCommand {
            user_id,
            name: "Alice Smith".into(),
            email: email.into(),
            role: role.into(),
            expected_version,
        }
    }

    #[tokio::test]
    async fn an_admin_updates_a_user_and_its_version_moves_on() {
        let users = InMemoryUsers::with_users(&["Alice"]);
        let alice = users.ids()[0];
        let events = RecordedEvents::default();

        let output = update(&users, &events)
            .execute(&admin(), command(alice, "alice.smith@example.com", "admin", Some(1)))
            .await
            .unwrap();

        assert_eq!(
            (output.name.as_str(), output.role.as_str(), output.version),
            ("Alice Smith", "admin", 2)
        );
        assert_eq!(
            events.all(),
            [UserEvent::Updated {
                user_id: UserId::new(alice),
                by: UserId::new(admin().id)
            }]
        );
    }

    #[tokio::test]
    async fn stale_versions_taken_emails_and_members_are_refused() {
        let users = InMemoryUsers::with_users(&["Alice", "Bruno"]);
        let (alice, bruno_email) = (users.ids()[0], "user2@example.com");
        let events = RecordedEvents::default();
        let run = |actor, command| {
            let update = update(&users, &events);
            async move { update.execute(&actor, command).await }
        };

        let stale = run(admin(), command(alice, "user1@example.com", "member", Some(7))).await;
        let taken = run(admin(), command(alice, bruno_email, "member", None)).await;
        let by_member = run(member(), command(alice, "user1@example.com", "member", None)).await;

        assert!(matches!(stale, Err(ApplicationError::Conflict)));
        assert_eq!(taken.unwrap_err().code(), "identity.email_taken");
        assert!(matches!(by_member, Err(ApplicationError::Forbidden)));
        assert!(events.all().is_empty());
    }

    #[tokio::test]
    async fn an_admin_cannot_take_away_their_own_admin_role() {
        let users = InMemoryUsers::with_users(&["Alice"]);
        let alice = users.ids()[0];
        update(&users, &RecordedEvents::default())
            .execute(&admin(), command(alice, "user1@example.com", "admin", None))
            .await
            .unwrap();
        let alice_as_admin = Actor {
            id: alice,
            is_admin: true,
        };

        let result = update(&users, &RecordedEvents::default())
            .execute(&alice_as_admin, command(alice, "user1@example.com", "member", None))
            .await;

        assert_eq!(result.unwrap_err().code(), "identity.cannot_demote_self");
    }
}
