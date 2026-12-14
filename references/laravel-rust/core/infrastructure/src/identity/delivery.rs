use super::{
    SendWelcomeEmail, UserCreated, UserModel, UserRegisteredV1, UserRemoved, UserRemovedV1, UserUpdated, UserUpdatedV1,
};
use crate::outbox::OutboxMessageModel;

/// Turns a stored identity event into the framework events, broadcasts and jobs it triggers.
pub(crate) async fn deliver(message: &OutboxMessageModel) -> laravel::Result<()> {
    match (message.event_type.as_str(), message.event_version) {
        ("identity.user_registered", 1) => {
            let event: UserRegisteredV1 = message.read()?;

            UserCreated {
                user_id: event.user_id,
                created_by: event.by,
            }
            .dispatch()
            .await?;

            if let Some(user) = UserModel::find(event.user_id).await? {
                SendWelcomeEmail {
                    message_id: message.id,
                    user,
                }
                .dispatch()
                .await?;
            }
        }
        ("identity.user_updated", 1) => {
            let event: UserUpdatedV1 = message.read()?;

            UserUpdated {
                user_id: event.user_id,
                updated_by: event.by,
            }
            .dispatch()
            .await?;
        }
        ("identity.user_removed", 1) => {
            let event: UserRemovedV1 = message.read()?;

            UserRemoved {
                user_id: event.user_id,
                removed_by: event.by,
            }
            .dispatch()
            .await?;
        }
        (other, version) => {
            return Err(laravel::Error::msg(format!(
                "unknown identity event `{other}` v{version}"
            )));
        }
    }

    Ok(())
}
