use jiff::Timestamp;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::ports::UserQueries;
use crate::{Actor, ApplicationError, Page};

pub struct ListUsersQuery {
    pub search: Option<String>,
    pub page: u64,
    pub per_page: u64,
}

/// A user as listings show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct UserSummary {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    /// `admin` or `member`.
    pub role: String,
    #[schema(value_type = String, format = DateTime)]
    pub created_at: Timestamp,
}

pub struct ListUsers<Q> {
    queries: Q,
}

impl<Q: UserQueries> ListUsers<Q> {
    pub fn new(queries: Q) -> Self {
        Self { queries }
    }

    /// Any signed-in user may list users.
    #[tracing::instrument(name = "identity.list_users", skip_all, fields(actor = %_actor.id), err(Display))]
    pub async fn execute(
        &self,
        _actor: &Actor,
        mut query: ListUsersQuery,
    ) -> Result<Page<UserSummary>, ApplicationError> {
        (query.page, query.per_page) = Page::<UserSummary>::bounds(query.page, query.per_page);
        query.search = query
            .search
            .map(|term| term.trim().to_owned())
            .filter(|term| !term.is_empty());

        self.queries.search(&query).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{InMemoryUsers, member};

    #[tokio::test]
    async fn it_normalizes_paging_and_blank_searches() {
        let users = InMemoryUsers::with_users(&["Alice", "Bruno", "Carla"]);

        let page = ListUsers::new(users)
            .execute(
                &member(),
                ListUsersQuery {
                    search: Some("   ".into()),
                    page: 0,
                    per_page: 0,
                },
            )
            .await
            .unwrap();

        assert_eq!(
            (page.current_page, page.per_page, page.total, page.items.len()),
            (1, 1, 3, 1)
        );
    }
}
