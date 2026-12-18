use uuid::Uuid;

use crate::ApplicationError;

/// Who runs a use case. Every use case receives one, so authorization is decided here, the same
/// way for web pages, the API, console commands and jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actor {
    pub id: Uuid,
    pub is_admin: bool,
}

impl Actor {
    /// The application itself, for work no person started, such as reacting to another
    /// context's event. It acts with an admin's rights and the nil id.
    pub fn system() -> Self {
        Self {
            id: Uuid::nil(),
            is_admin: true,
        }
    }

    pub fn require_admin(&self) -> Result<(), ApplicationError> {
        if !self.is_admin {
            return Err(ApplicationError::Forbidden);
        }

        Ok(())
    }
}
