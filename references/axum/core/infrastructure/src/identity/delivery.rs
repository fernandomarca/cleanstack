//! Turns a stored identity event into the jobs it triggers and the broadcast it
//! makes: the audit listener for every event, the welcome email for a registration
//! whose user is still there, and the `UserCreated`/`UserUpdated`/`UserRemoved`
//! event on the `private-users` channel. Dispatching and publishing happen inside
//! the relay's transaction, so a queue or a broadcaster that refuses fails the
//! delivery and the relay retries the message instead of marking it published with
//! its jobs or its broadcast lost. A job may therefore run a moment before the
//! relay marks the message published, and a retried delivery may broadcast twice;
//! both jobs are idempotent through the inbox, the broadcast is at-least-once, and
//! the user row they read was committed by the registration itself. With realtime
//! off (`BROADCAST_CONNECTION=log`) publishing only records in the log and never
//! fails the delivery. The payloads carry no email or name, as in the Laravel for
//! Rust reference.

use sea_orm::EntityTrait;

use super::listeners::{LogUserEvent, UserEvent};
use super::model::user;
use super::{SendWelcomeEmail, UserCreated, UserRegisteredV1, UserRemoved, UserRemovedV1, UserUpdated, UserUpdatedV1};
use crate::broadcast::{BroadcastEvent, Broadcaster, USERS_CHANNEL};
use crate::outbox::OutboxMessage;
use crate::queue::{self, Job};
use crate::shared::{self, Database, Error, Result};

pub(crate) async fn deliver(db: &Database, broadcaster: &Broadcaster, message: &OutboxMessage) -> Result<()> {
    let correlation_id = message.correlation_id.clone();
    match (message.event_type.as_str(), message.event_version) {
        ("identity.user_registered", 1) => {
            let event: UserRegisteredV1 = message.read()?;
            let created = UserCreated {
                user_id: event.user_id,
                created_by: event.by,
            };
            queue::dispatch(Job::LogUserEvent(LogUserEvent {
                event: UserEvent::Created(created),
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

            broadcaster
                .publish(BroadcastEvent::new(USERS_CHANNEL, "UserCreated", created)?)
                .await?;
        }
        ("identity.user_updated", 1) => {
            let event: UserUpdatedV1 = message.read()?;
            let updated = UserUpdated {
                user_id: event.user_id,
                updated_by: event.by,
            };
            queue::dispatch(Job::LogUserEvent(LogUserEvent {
                event: UserEvent::Updated(updated),
                correlation_id,
            }))
            .await?;
            broadcaster
                .publish(BroadcastEvent::new(USERS_CHANNEL, "UserUpdated", updated)?)
                .await?;
        }
        ("identity.user_removed", 1) => {
            let event: UserRemovedV1 = message.read()?;
            let removed = UserRemoved {
                user_id: event.user_id,
                removed_by: event.by,
            };
            queue::dispatch(Job::LogUserEvent(LogUserEvent {
                event: UserEvent::Removed(removed),
                correlation_id,
            }))
            .await?;
            broadcaster
                .publish(BroadcastEvent::new(USERS_CHANNEL, "UserRemoved", removed)?)
                .await?;
        }
        (other, version) => {
            return Err(Error::msg(format!("unknown identity event `{other}` v{version}")));
        }
    }

    Ok(())
}
