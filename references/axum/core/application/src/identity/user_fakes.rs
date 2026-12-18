//! In-memory fakes for the identity ports, shared by its use cases' tests and by the contract
//! checks (`crate::testing::contract`) that keep them truthful to the Laravel adapters.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use domain::identity::{Email, PasswordHash, Role, User, UserId, UserName};
use uuid::Uuid;

use super::ports::{PasswordHasher, UserQueries, UserRepository};
use super::{ListUsersQuery, UserSummary};
use crate::ports::{Clock, Result};
use crate::testing::FixedClock;
use crate::{ApplicationError, Page};

pub struct FakeHasher;

impl PasswordHasher for FakeHasher {
    async fn hash(&self, plain: &str) -> Result<PasswordHash> {
        Ok(PasswordHash::new(format!("hashed:{plain}")))
    }
}

#[derive(Clone)]
struct StoredUser {
    name: String,
    email: String,
    password: String,
    role: Role,
    version: u64,
}

#[derive(Clone, Default)]
pub struct InMemoryUsers {
    rows: Arc<Mutex<BTreeMap<Uuid, StoredUser>>>,
}

impl InMemoryUsers {
    /// Stores one member per name, with ids 1, 2, 3...
    pub fn with_users(names: &[&str]) -> Self {
        let users = Self::default();

        for (index, name) in names.iter().enumerate() {
            users.rows.lock().unwrap().insert(
                Uuid::from_u128(index as u128 + 1),
                StoredUser {
                    name: (*name).to_owned(),
                    email: format!("user{}@example.com", index + 1),
                    password: "hash".into(),
                    role: Role::Member,
                    version: 1,
                },
            );
        }

        users
    }

    pub fn ids(&self) -> Vec<Uuid> {
        self.rows.lock().unwrap().keys().copied().collect()
    }

    pub fn get(&self, id: UserId) -> Option<User> {
        self.rows.lock().unwrap().get(&id.value()).map(|row| {
            User::restore(
                id,
                UserName::parse(&row.name).unwrap(),
                Email::parse(&row.email).unwrap(),
                PasswordHash::new(row.password.clone()),
                row.role,
                row.version,
            )
        })
    }

    pub fn count(&self) -> usize {
        self.rows.lock().unwrap().len()
    }
}

impl UserRepository for InMemoryUsers {
    async fn email_exists(&self, email: &Email) -> Result<bool> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .values()
            .any(|row| row.email == email.as_str()))
    }

    async fn find(&self, id: UserId) -> Result<Option<User>> {
        Ok(self.get(id))
    }

    async fn add(&self, user: &User) -> Result<()> {
        self.rows.lock().unwrap().insert(
            user.id().value(),
            StoredUser {
                name: user.name().as_str().into(),
                email: user.email().as_str().into(),
                password: user.password().as_str().into(),
                role: user.role(),
                version: 1,
            },
        );
        Ok(())
    }

    async fn save(&self, user: &User) -> Result<u64> {
        let mut rows = self.rows.lock().unwrap();
        let row = rows.get_mut(&user.id().value()).ok_or(ApplicationError::NotFound)?;
        if row.version != user.version() {
            return Err(ApplicationError::Conflict);
        }

        row.name = user.name().as_str().into();
        row.email = user.email().as_str().into();
        row.role = user.role();
        row.version += 1;

        Ok(row.version)
    }

    async fn remove(&self, user: &User) -> Result<()> {
        self.rows.lock().unwrap().remove(&user.id().value());
        Ok(())
    }
}

impl UserQueries for InMemoryUsers {
    async fn search(&self, query: &ListUsersQuery) -> Result<Page<UserSummary>> {
        let term = query.search.as_deref().map(str::to_lowercase);
        let mut matches: Vec<(Uuid, StoredUser)> = self
            .rows
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, row)| {
                term.as_deref().is_none_or(|term| {
                    row.name.to_lowercase().contains(term) || row.email.to_lowercase().contains(term)
                })
            })
            .map(|(id, row)| (*id, row.clone()))
            .collect();
        matches.sort_by(|(a_id, a), (b_id, b)| a.name.cmp(&b.name).then(a_id.cmp(b_id)));

        let total = matches.len() as u64;
        let items = matches
            .into_iter()
            .skip(((query.page - 1) * query.per_page) as usize)
            .take(query.per_page as usize)
            .map(|(id, row)| UserSummary {
                id,
                name: row.name,
                email: row.email,
                role: row.role.as_str().to_owned(),
                created_at: FixedClock::default().now(),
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
