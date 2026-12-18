//! Turns a stored identity event into the jobs it triggers: the audit listener for
//! every event, and the welcome email for a registration whose user is still there.
//! Dispatching happens inside the relay's transaction, so a queue that refuses the job
//! fails the delivery and the relay retries the message instead of marking it
//! published with its jobs lost. A job may therefore run a moment before the relay
//! marks the message published; both jobs are idempotent through the inbox, and the
//! user row they read was committed by the registration itself. The broadcast channel
//! arrives in a later phase (ADR 0008).

use sea_orm::EntityTrait;

use super::listeners::{LogUserEvent, UserEvent};
use super::model::user;
use super::{SendWelcomeEmail, UserCreated, UserRegisteredV1, UserRemoved, UserRemovedV1, UserUpdated, UserUpdatedV1};
use crate::outbox::OutboxMessage;
use crate::queue::{self, Job};
use crate::shared::{self, Database, Error, Result};

pub(crate) async fn deliver(db: &Database, message: &OutboxMessage) -> Result<()> {
    let correlation_id = message.correlation_id.clone();
    match (message.event_type.as_str(), message.event_version) {
        ("identity.user_registered", 1) => {
            let event: UserRegisteredV1 = message.read()?;
            queue::dispatch(Job::LogUserEvent(LogUserEvent {
                event: UserEvent::Created(UserCreated {
                    user_id: event.user_id,
                    created_by: event.by,
                }),
                correlation_id: correlation_id.clone(),
            }))
            .await?;

            let user = user::Entity::find_by_id(event.user_id)
                .one(&shared::executor(db.pool()))
                .await?;
            match user {
                Some(user) => {
                    queue::dispatch(Job::SendWelcomeEmail(SendWelcomeEmail {
                        message_id: message.id,
                        user_id: user.id,
                        email: user.email,
                        name: user.name,
                        correlation_id,
                    }))
                    .await?;
                }
                None => {
                    tracing::debug!(user_id = %event.user_id, "registered user already gone; nothing to welcome")
                }
            }
        }
        ("identity.user_updated", 1) => {
            let event: UserUpdatedV1 = message.read()?;
            queue::dispatch(Job::LogUserEvent(LogUserEvent {
                event: UserEvent::Updated(UserUpdated {
                    user_id: event.user_id,
                    updated_by: event.by,
                }),
                correlation_id,
            }))
            .await?;
        }
        ("identity.user_removed", 1) => {
            let event: UserRemovedV1 = message.read()?;
            queue::dispatch(Job::LogUserEvent(LogUserEvent {
                event: UserEvent::Removed(UserRemoved {
                    user_id: event.user_id,
                    removed_by: event.by,
                }),
                correlation_id,
            }))
            .await?;
        }
        (other, version) => {
            return Err(Error::msg(format!("unknown identity event `{other}` v{version}")));
        }
    }

    Ok(())
}
