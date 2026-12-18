//! Identity's audit listeners: one log line per user event, run as a queued job so the
//! relay that delivered the event does not wait on them and they survive a restart
//! between delivery and logging. The Laravel for Rust reference's listeners of the
//! same names log the same lines.

use serde::{Deserialize, Serialize};

use super::{UserCreated, UserRemoved, UserUpdated};
use crate::shared::Result;

/// The user events the audit listener follows, as delivery hands them over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum UserEvent {
    Created(UserCreated),
    Updated(UserUpdated),
    Removed(UserRemoved),
}

/// Logs one user event: the audit trail's line for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogUserEvent {
    pub event: UserEvent,
    /// The request that caused the event, traced through the outbox into this job.
    pub correlation_id: Option<String>,
}

impl LogUserEvent {
    pub(crate) async fn handle(&self) -> Result<()> {
        let correlation_id = self.correlation_id.as_deref().unwrap_or_default();
        match self.event {
            UserEvent::Created(event) => {
                tracing::info!(user_id = %event.user_id, created_by = %event.created_by, correlation_id, "user created")
            }
            UserEvent::Updated(event) => {
                tracing::info!(user_id = %event.user_id, updated_by = %event.updated_by, correlation_id, "user updated")
            }
            UserEvent::Removed(event) => {
                tracing::info!(user_id = %event.user_id, removed_by = %event.removed_by, correlation_id, "user removed")
            }
        }
        Ok(())
    }
}
