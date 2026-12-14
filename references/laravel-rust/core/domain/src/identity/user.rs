use std::fmt;

use uuid::Uuid;

use crate::shared::{DomainRule, RuleKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UserId(Uuid);

impl UserId {
    pub fn new(value: Uuid) -> Self {
        Self(value)
    }

    pub fn value(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for UserId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserName(String);

impl UserName {
    pub const MAX_LENGTH: usize = 255;

    pub fn parse(value: &str) -> Result<Self, UserError> {
        let value = value.trim();

        if value.is_empty() || value.chars().count() > Self::MAX_LENGTH {
            return Err(UserError::InvalidName);
        }

        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email(String);

impl Email {
    pub const MAX_LENGTH: usize = 255;

    pub fn parse(value: &str) -> Result<Self, UserError> {
        let value = value.trim().to_lowercase();

        let Some((local, domain)) = value.split_once('@') else {
            return Err(UserError::InvalidEmail);
        };

        let valid_domain = domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.');

        if local.is_empty() || !valid_domain || domain.contains('@') || value.len() > Self::MAX_LENGTH {
            return Err(UserError::InvalidEmail);
        }

        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A hash produced outside the domain; the domain stores it but never computes or reveals it.
#[derive(Clone, PartialEq, Eq)]
pub struct PasswordHash(String);

impl PasswordHash {
    pub fn new(hash: String) -> Self {
        Self(hash)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for PasswordHash {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PasswordHash([redacted])")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Admin,
    Member,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Member => "member",
        }
    }

    pub fn parse(value: &str) -> Result<Self, UserError> {
        match value {
            "admin" => Ok(Self::Admin),
            "member" => Ok(Self::Member),
            _ => Err(UserError::InvalidRole),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserEvent {
    Registered { user_id: UserId, by: UserId },
    Updated { user_id: UserId, by: UserId },
    Removed { user_id: UserId, by: UserId },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UserError {
    #[error("The name must have between 1 and 255 characters.")]
    InvalidName,
    #[error("The email must be a valid email address.")]
    InvalidEmail,
    #[error("The role must be admin or member.")]
    InvalidRole,
    #[error("Users cannot remove themselves.")]
    CannotRemoveSelf,
    #[error("Admins cannot take away their own admin role.")]
    CannotDemoteSelf,
}

impl DomainRule for UserError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidName => "identity.invalid_name",
            Self::InvalidEmail => "identity.invalid_email",
            Self::InvalidRole => "identity.invalid_role",
            Self::CannotRemoveSelf => "identity.cannot_remove_self",
            Self::CannotDemoteSelf => "identity.cannot_demote_self",
        }
    }

    fn kind(&self) -> RuleKind {
        match self {
            Self::InvalidName => RuleKind::InvalidInput { field: "name" },
            Self::InvalidEmail => RuleKind::InvalidInput { field: "email" },
            Self::InvalidRole => RuleKind::InvalidInput { field: "role" },
            Self::CannotRemoveSelf | Self::CannotDemoteSelf => RuleKind::Forbidden,
        }
    }
}

/// The user aggregate. Its identity is chosen before it is stored, so a `User` is always complete.
///
/// `version` counts the stored changes; repositories use it to refuse stale writes.
#[derive(Debug)]
pub struct User {
    id: UserId,
    name: UserName,
    email: Email,
    password: PasswordHash,
    role: Role,
    version: u64,
    events: Vec<UserEvent>,
}

impl User {
    pub fn register(id: UserId, name: UserName, email: Email, password: PasswordHash, role: Role, by: UserId) -> Self {
        Self {
            id,
            name,
            email,
            password,
            role,
            version: 0,
            events: vec![UserEvent::Registered { user_id: id, by }],
        }
    }

    pub fn restore(id: UserId, name: UserName, email: Email, password: PasswordHash, role: Role, version: u64) -> Self {
        Self {
            id,
            name,
            email,
            password,
            role,
            version,
            events: Vec::new(),
        }
    }

    /// Changes the user's name, email and role, as `by` asks. An admin never takes away their own
    /// admin role, so the last admin cannot lock everyone out by mistake.
    pub fn update(&mut self, name: UserName, email: Email, role: Role, by: UserId) -> Result<(), UserError> {
        if self.id == by && self.role == Role::Admin && role != Role::Admin {
            return Err(UserError::CannotDemoteSelf);
        }

        self.name = name;
        self.email = email;
        self.role = role;
        self.events.push(UserEvent::Updated { user_id: self.id, by });

        Ok(())
    }

    pub fn remove(&mut self, by: UserId) -> Result<(), UserError> {
        if self.id == by {
            return Err(UserError::CannotRemoveSelf);
        }

        self.events.push(UserEvent::Removed { user_id: self.id, by });

        Ok(())
    }

    pub fn pull_events(&mut self) -> Vec<UserEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn id(&self) -> UserId {
        self.id
    }

    pub fn name(&self) -> &UserName {
        &self.name
    }

    pub fn email(&self) -> &Email {
        &self.email
    }

    pub fn password(&self) -> &PasswordHash {
        &self.password
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn version(&self) -> u64 {
        self.version
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: u128) -> UserId {
        UserId::new(Uuid::from_u128(value))
    }

    fn user(user_id: UserId) -> User {
        User::restore(
            user_id,
            UserName::parse("Jane Doe").unwrap(),
            Email::parse("jane@example.com").unwrap(),
            PasswordHash::new("hash".into()),
            Role::Member,
            1,
        )
    }

    fn admin(user_id: UserId) -> User {
        User::restore(
            user_id,
            UserName::parse("Ada Admin").unwrap(),
            Email::parse("ada@example.com").unwrap(),
            PasswordHash::new("hash".into()),
            Role::Admin,
            1,
        )
    }

    #[test]
    fn emails_are_normalized_and_validated() {
        assert_eq!(Email::parse(" Jane@Example.COM ").unwrap().as_str(), "jane@example.com");

        for invalid in [
            "no-at-sign",
            "a@no-dot",
            "@example.com",
            "a@.example.com",
            "a@example.",
            "a@b@example.com",
        ] {
            assert_eq!(Email::parse(invalid), Err(UserError::InvalidEmail), "{invalid}");
        }
    }

    #[test]
    fn names_cannot_be_blank_or_too_long() {
        assert_eq!(UserName::parse("   "), Err(UserError::InvalidName));
        assert_eq!(UserName::parse(&"a".repeat(256)), Err(UserError::InvalidName));
    }

    #[test]
    fn registration_is_announced_with_who_registered() {
        let mut user = User::register(
            id(7),
            UserName::parse("Jane Doe").unwrap(),
            Email::parse("jane@example.com").unwrap(),
            PasswordHash::new("hash".into()),
            Role::Member,
            id(1),
        );

        assert_eq!(
            user.pull_events(),
            [UserEvent::Registered {
                user_id: id(7),
                by: id(1)
            }]
        );
        assert!(user.pull_events().is_empty());
    }

    #[test]
    fn users_cannot_remove_themselves() {
        let mut user = user(id(7));

        assert_eq!(user.remove(id(7)), Err(UserError::CannotRemoveSelf));
        assert!(user.pull_events().is_empty());

        user.remove(id(1)).unwrap();
        assert_eq!(
            user.pull_events(),
            [UserEvent::Removed {
                user_id: id(7),
                by: id(1)
            }]
        );
    }

    #[test]
    fn an_update_is_announced_with_who_made_it() {
        let mut user = user(id(7));

        user.update(
            UserName::parse("Jane Smith").unwrap(),
            Email::parse("jane.smith@example.com").unwrap(),
            Role::Admin,
            id(1),
        )
        .unwrap();

        assert_eq!((user.name().as_str(), user.role()), ("Jane Smith", Role::Admin));
        assert_eq!(
            user.pull_events(),
            [UserEvent::Updated {
                user_id: id(7),
                by: id(1)
            }]
        );
    }

    #[test]
    fn admins_cannot_take_away_their_own_admin_role() {
        let mut ada = admin(id(7));
        let same = |ada: &mut User, role| {
            ada.update(
                UserName::parse("Ada").unwrap(),
                Email::parse("ada@example.com").unwrap(),
                role,
                id(7),
            )
        };

        assert_eq!(same(&mut ada, Role::Member), Err(UserError::CannotDemoteSelf));
        assert_eq!(ada.role(), Role::Admin, "nothing changed");
        assert!(same(&mut ada, Role::Admin).is_ok(), "they may still change their name");

        let mut other = admin(id(8));
        assert!(
            other
                .update(
                    UserName::parse("Ada").unwrap(),
                    Email::parse("ada@example.com").unwrap(),
                    Role::Member,
                    id(7)
                )
                .is_ok(),
            "another admin may demote them"
        );
    }

    #[test]
    fn broken_rules_have_stable_codes() {
        assert_eq!(UserError::CannotRemoveSelf.code(), "identity.cannot_remove_self");
        assert_eq!(UserError::CannotDemoteSelf.code(), "identity.cannot_demote_self");
        assert_eq!(UserError::CannotDemoteSelf.kind(), RuleKind::Forbidden);
        assert_eq!(
            UserError::InvalidEmail.kind(),
            RuleKind::InvalidInput { field: "email" }
        );
    }

    #[test]
    fn password_hashes_are_redacted_in_debug_output() {
        assert_eq!(
            format!("{:?}", PasswordHash::new("secret".into())),
            "PasswordHash([redacted])"
        );
    }
}
