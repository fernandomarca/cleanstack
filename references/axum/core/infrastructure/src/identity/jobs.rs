//! Identity's queued jobs. Delivery dispatches them; the queue worker runs them
//! (`crate::queue`), with the retries each job declares there.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::inbox;
use crate::mail::Mailer;
use crate::shared::{Database, Result};

/// Welcomes a new user once per `identity.user_registered` message, however often it
/// arrives: the inbox remembers the message, so a redelivered job sends no second
/// email. The name and email are the snapshot delivery took, as the Laravel for Rust
/// reference's job carries the user row itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendWelcomeEmail {
    /// The outbox message that asked for this email: the inbox's idempotency key.
    pub message_id: Uuid,
    pub user_id: Uuid,
    pub email: String,
    pub name: String,
    /// The request that registered the user, traced through the outbox into this job.
    pub correlation_id: Option<String>,
}

impl SendWelcomeEmail {
    pub(crate) async fn handle(&self, db: &Database, mailer: &Mailer, app_name: &str) -> Result<()> {
        let sent = inbox::once(
            db,
            "identity.send_welcome_email",
            self.message_id,
            Box::pin(async {
                mailer
                    .send_text(
                        &self.email,
                        &self.name,
                        &format!("Welcome to {app_name}"),
                        &format!("Hi {}! Your {app_name} account has been created.", self.name),
                    )
                    .await
            }),
        )
        .await?;

        if sent {
            tracing::info!(
                user_id = %self.user_id,
                correlation_id = self.correlation_id.as_deref().unwrap_or_default(),
                "welcome email sent"
            );
        }

        Ok(())
    }
}
