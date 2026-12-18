use domain::identity::{User, UserId};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::ports::UserRepository;
use crate::{Actor, ApplicationError};

pub struct GetUserQuery {
    pub user_id: Uuid,
}

/// A user, with the version to send back as `expected_version` when changing it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct UserOutput {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    /// `admin` or `member`.
    pub role: String,
    pub version: u64,
}

impl UserOutput {
    pub(super) fn new(user: &User, version: u64) -> Self {
        Self {
            id: user.id().value(),
            name: user.name().as_str().to_owned(),
            email: user.email().as_str().to_owned(),
            role: user.role().as_str().to_owned(),
            version,
        }
    }
}

pub struct GetUser<R> {
    users: R,
}

impl<R: UserRepository> GetUser<R> {
    pub fn new(users: R) -> Self {
        Self { users }
    }

    /// Any signed-in user may see a user, as they may list them.
    #[tracing::instrument(name = "identity.get_user", skip_all, fields(actor = %_actor.id, user = %query.user_id), err(Display))]
    pub async fn execute(&self, _actor: &Actor, query: GetUserQuery) -> Result<UserOutput, ApplicationError> {
        let user = self
            .users
            .find(UserId::new(query.user_id))
            .await?
            .ok_or(ApplicationError::NotFound)?;

        Ok(UserOutput::new(&user, user.version()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{InMemoryUsers, member};

    #[tokio::test]
    async fn it_shows_a_user_with_its_version_and_reports_a_missing_one() {
        let users = InMemoryUsers::with_users(&["Alice"]);
        let get = GetUser::new(users.clone());

        let alice = get
            .execute(
                &member(),
                GetUserQuery {
                    user_id: users.ids()[0],
                },
            )
            .await
            .unwrap();
        assert_eq!(
            (alice.name.as_str(), alice.role.as_str(), alice.version),
            ("Alice", "member", 1)
        );

        let missing = get
            .execute(
                &member(),
                GetUserQuery {
                    user_id: Uuid::from_u128(99),
                },
            )
            .await;
        assert!(matches!(missing, Err(ApplicationError::NotFound)));
    }
}
