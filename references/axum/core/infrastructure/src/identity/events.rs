//! Identity's framework events: what delivery turns stored integration events into, for
//! the audit listeners (queued, in `listeners`) and the `private-users` broadcast. The
//! shapes match the Laravel for Rust reference's, and they serialize because the
//! listener job carries them through the queue and the broadcast carries them over
//! Redis pub/sub.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserCreated {
    pub user_id: Uuid,
    pub created_by: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserRemoved {
    pub user_id: Uuid,
    pub removed_by: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserUpdated {
    pub user_id: Uuid,
    pub updated_by: Uuid,
}
