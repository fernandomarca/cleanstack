use domain::identity::{Email, Role, User, UserEvent, UserId, UserName};

use super::UserOutput;
use super::ports::{PasswordHasher, UserRepository};
use crate::ports::{EventPublisher, IdGenerator, UnitOfWork};
use crate::{Actor, ApplicationError};

pub struct RegisterUserCommand {
    pub name: String,
    pub email: String,
    pub password: String,
    /// `admin` or `member`; members by default.
    pub role: Option<String>,
}

pub struct RegisterUser<R, H, I, P, U> {
    users: R,
    hasher: H,
    ids: I,
    events: P,
    transaction: U,
}

impl<R, H, I, P, U> RegisterUser<R, H, I, P, U>
where
    R: UserRepository,
    H: PasswordHasher,
    I: IdGenerator,
    P: EventPublisher<UserEvent>,
    U: UnitOfWork,
{
    pub fn new(users: R, hasher: H, ids: I, events: P, transaction: U) -> Self {
        Self {
            users,
            hasher,
            ids,
            events,
            transaction,
        }
    }

    #[tracing::instrument(name = "identity.register_user", skip_all, fields(actor = %actor.id), err(Display))]
    pub async fn execute(&self, actor: &Actor, command: RegisterUserCommand) -> Result<UserOutput, ApplicationError> {
        actor.require_admin()?;

        let name = UserName::parse(&command.name)?;
        let email = Email::parse(&command.email)?;
        let role = command.role.as_deref().map_or(Ok(Role::Member), Role::parse)?;
        // Hash before opening the transaction: bcrypt is slow on purpose...
        let password = self.hasher.hash(&command.password).await?;
        let mut user = User::register(
            UserId::new(self.ids.next()),
            name,
            email,
            password,
            role,
            UserId::new(actor.id),
        );

        self.transaction
            .run(Box::pin(async move {
                if self.users.email_exists(user.email()).await? {
                    return Err(ApplicationError::EmailTaken);
                }

                self.users.add(&user).await?;
                self.events.publish(user.pull_events()).await?;

                Ok(UserOutput::new(&user, 1))
            }))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeHasher, InMemoryUsers, InlineTransaction, RecordedEvents, SequentialIds, admin, member};

    fn command(email: &str) -> RegisterUserCommand {
        RegisterUserCommand {
            name: "Jane Doe".into(),
            email: email.into(),
            password: "a-password".into(),
            role: None,
        }
    }

    type Register =
        RegisterUser<InMemoryUsers, FakeHasher, SequentialIds, RecordedEvents<UserEvent>, InlineTransaction>;

    fn register(users: &InMemoryUsers, events: &RecordedEvents<UserEvent>) -> Register {
        RegisterUser::new(
            users.clone(),
            FakeHasher,
            SequentialIds::default(),
            events.clone(),
            InlineTransaction::default(),
        )
    }

    #[tokio::test]
    async fn it_stores_the_user_and_publishes_the_registration() {
        let users = InMemoryUsers::default();
        let events = RecordedEvents::default();

        let output = register(&users, &events)
            .execute(&admin(), command("Jane@Example.com"))
            .await
            .unwrap();

        assert_eq!(output.email, "jane@example.com");
        assert_eq!((output.role.as_str(), output.version), ("member", 1));
        let stored = users.get(UserId::new(output.id)).unwrap();
        assert_eq!(stored.password().as_str(), "hashed:a-password");
        assert_eq!(
            events.all(),
            [UserEvent::Registered {
                user_id: UserId::new(output.id),
                by: UserId::new(admin().id)
            }]
        );
    }

    #[tokio::test]
    async fn only_admins_register_users() {
        let users = InMemoryUsers::default();

        let result = register(&users, &RecordedEvents::default())
            .execute(&member(), command("jane@example.com"))
            .await;

        assert!(matches!(result, Err(ApplicationError::Forbidden)));
        assert_eq!(users.count(), 0);
    }

    #[tokio::test]
    async fn it_runs_inside_a_transaction() {
        let transaction = InlineTransaction::default();

        RegisterUser::new(
            InMemoryUsers::default(),
            FakeHasher,
            SequentialIds::default(),
            RecordedEvents::default(),
            transaction.clone(),
        )
        .execute(&admin(), command("jane@example.com"))
        .await
        .unwrap();

        assert_eq!(transaction.runs(), 1);
    }

    #[tokio::test]
    async fn a_taken_email_is_rejected_without_side_effects() {
        let users = InMemoryUsers::default();
        let events = RecordedEvents::default();
        register(&users, &events)
            .execute(&admin(), command("jane@example.com"))
            .await
            .unwrap();

        let result = register(&users, &events)
            .execute(&admin(), command("JANE@example.com"))
            .await;

        assert!(matches!(result, Err(ApplicationError::EmailTaken)));
        assert_eq!(result.unwrap_err().code(), "identity.email_taken");
        assert_eq!(users.count(), 1);
        assert_eq!(events.all().len(), 1);
    }

    #[tokio::test]
    async fn invalid_input_breaks_a_domain_rule() {
        let result = register(&InMemoryUsers::default(), &RecordedEvents::default())
            .execute(&admin(), command("invalid"))
            .await;

        assert_eq!(result.unwrap_err().code(), "identity.invalid_email");
    }
}
