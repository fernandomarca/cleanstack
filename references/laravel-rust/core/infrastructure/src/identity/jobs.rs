use laravel::mail::{self, Message};
use laravel::queue::{Queueable, job};
use uuid::Uuid;

use super::UserModel;
use crate::inbox;

/// Welcomes a new user once per `identity.user_registered` message, however often it arrives.
#[derive(Queueable)]
pub struct SendWelcomeEmail {
    /// The outbox message that asked for this email: the inbox's idempotency key.
    pub message_id: Uuid,
    pub user: UserModel,
}

#[job(name = "users.send_welcome_email", tries = 3, backoff = [10.seconds(), 1.minutes()])]
impl SendWelcomeEmail {
    async fn handle(self) -> laravel::Result<()> {
        let user = &self.user;
        let app_name = &laravel::config().app.name;

        let sent = inbox::once("identity.send_welcome_email", self.message_id, async || {
            mail::to((user.email.as_str(), user.name.as_str()))
                .send(
                    Message::new()
                        .subject(format!("Welcome to {app_name}"))
                        .text(format!("Hi {}! Your {app_name} account has been created.", user.name)),
                )
                .await?;

            Ok(())
        })
        .await?;

        if sent {
            tracing::info!(user_id = %user.id, "welcome email sent");
        }

        Ok(())
    }

    async fn failed(self, _error: &laravel::Error) {
        tracing::warn!(user_id = %self.user.id, "welcome email failed permanently");
    }
}
