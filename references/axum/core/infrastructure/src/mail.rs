//! Sending email, through `lettre` over SMTP or the log driver (ADR 0008). The settings
//! mirror the Laravel for Rust reference's `MAIL_*` environment: `MAIL_MAILER=log` (the
//! default) writes each message to the log instead of sending it, which is what local
//! development wants; `MAIL_MAILER=smtp` sends through `MAIL_HOST` with the optional
//! `MAIL_USERNAME`/`MAIL_PASSWORD` credentials and `MAIL_ENCRYPTION` (`tls`, `starttls`
//! or `none`). There is no silent driver: an unknown `MAIL_MAILER`, or `smtp` without a
//! host, is a configuration error named at startup, and a failed send is an error the
//! calling job retries — never a dropped message nobody hears about.

use std::sync::{Arc, Mutex};

use lettre::message::{Mailbox, header::ContentType};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::Tls;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::shared::{Error, Result};

/// Where mail goes, from the `MAIL_*` environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailConfig {
    /// `log` or `smtp`.
    pub mailer: String,
    /// The sender every message carries (`MAIL_FROM_ADDRESS`).
    pub from_address: String,
    /// The sender's display name (`MAIL_FROM_NAME`), when set.
    pub from_name: Option<String>,
    /// The SMTP host (`MAIL_HOST`), required by the `smtp` mailer.
    pub host: Option<String>,
    /// The SMTP port (`MAIL_PORT`); the encryption's usual port when unset.
    pub port: Option<u16>,
    /// The SMTP username (`MAIL_USERNAME`), when the relay wants credentials.
    pub username: Option<String>,
    /// The SMTP password (`MAIL_PASSWORD`).
    pub password: Option<String>,
    /// `tls` (implicit, port 465), `starttls` (port 587) or `none` (port 25).
    pub encryption: String,
}

impl MailConfig {
    /// Reads the `MAIL_*` settings through `var`, the way the edge's configuration reads
    /// the environment. Empty values count as unset, as in a copied `.env.example`.
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let set = |key: &str| var(key).filter(|value| !value.trim().is_empty());
        let mailer = set("MAIL_MAILER").unwrap_or_else(|| "log".to_owned());
        if mailer != "log" && mailer != "smtp" {
            return Err(Error::msg(format!(
                "MAIL_MAILER=`{mailer}` is not a mailer this application has: use `log` or `smtp`"
            )));
        }
        let encryption = set("MAIL_ENCRYPTION").unwrap_or_else(|| "tls".to_owned());
        if !["tls", "starttls", "none"].contains(&encryption.as_str()) {
            return Err(Error::msg(format!(
                "MAIL_ENCRYPTION=`{encryption}` is not an encryption this application has: \
                 use `tls`, `starttls` or `none`"
            )));
        }
        let port = match set("MAIL_PORT") {
            None => None,
            Some(value) => Some(
                value
                    .parse()
                    .map_err(|_| Error::msg(format!("MAIL_PORT=`{value}` is not a port number")))?,
            ),
        };
        let config = Self {
            mailer,
            from_address: set("MAIL_FROM_ADDRESS").unwrap_or_else(|| "hello@example.com".to_owned()),
            from_name: set("MAIL_FROM_NAME"),
            host: set("MAIL_HOST"),
            port,
            username: set("MAIL_USERNAME"),
            password: set("MAIL_PASSWORD"),
            encryption,
        };
        if config.mailer == "smtp" && config.host.is_none() {
            return Err(Error::msg(
                "MAIL_MAILER=smtp needs MAIL_HOST: set it, or use MAIL_MAILER=log to write mail to the log",
            ));
        }
        Ok(config)
    }
}

impl Default for MailConfig {
    fn default() -> Self {
        Self::from_vars(|_| None).expect("the defaults are valid")
    }
}

/// One message, as the log driver writes it and the fake remembers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentMail {
    pub to_address: String,
    pub to_name: String,
    pub subject: String,
    pub text: String,
}

/// The application's mailer: SMTP through lettre, the log, or — in tests — a fake that
/// remembers what would have been sent, the way the reference's `mail::fake` does.
#[derive(Clone)]
pub enum Mailer {
    Log {
        from: Mailbox,
    },
    Smtp {
        from: Mailbox,
        transport: AsyncSmtpTransport<Tokio1Executor>,
    },
    Fake {
        from: Mailbox,
        sent: Arc<Mutex<Vec<SentMail>>>,
    },
}

impl std::fmt::Debug for Mailer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Log { .. } => formatter.write_str("Mailer::Log"),
            Self::Smtp { .. } => formatter.write_str("Mailer::Smtp"),
            Self::Fake { .. } => formatter.write_str("Mailer::Fake"),
        }
    }
}

impl Mailer {
    /// Builds the mailer the configuration asks for. A bad sender address or SMTP host
    /// fails here, at startup, not on the first message.
    pub fn from_config(config: &MailConfig) -> Result<Self> {
        let from = mailbox(&config.from_address, config.from_name.as_deref())
            .map_err(|error| Error::msg(format!("MAIL_FROM_ADDRESS is not an address: {error}")))?;
        match config.mailer.as_str() {
            "log" => Ok(Self::Log { from }),
            "smtp" => {
                let host = config.host.as_deref().expect("from_vars requires MAIL_HOST for smtp");
                let mut builder = match config.encryption.as_str() {
                    "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(host)
                        .map_err(|error| Error::msg(format!("MAIL_HOST=`{host}`: {error}")))?,
                    "starttls" => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)
                        .map_err(|error| Error::msg(format!("MAIL_HOST=`{host}`: {error}")))?,
                    _ => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host).tls(Tls::None),
                };
                let port = config.port.unwrap_or(match config.encryption.as_str() {
                    "tls" => 465,
                    "starttls" => 587,
                    _ => 25,
                });
                builder = builder.port(port);
                if let (Some(username), Some(password)) = (&config.username, &config.password) {
                    builder = builder.credentials(Credentials::new(username.clone(), password.clone()));
                }
                Ok(Self::Smtp {
                    from,
                    transport: builder.build(),
                })
            }
            other => Err(Error::msg(format!(
                "MAIL_MAILER=`{other}` is not a mailer this application has"
            ))),
        }
    }

    /// A mailer that remembers messages instead of sending them, for tests.
    pub fn fake() -> Self {
        Self::Fake {
            from: mailbox("hello@example.com", None).expect("a literal address parses"),
            sent: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// What the fake was asked to send, oldest first. Empty for the real mailers.
    pub fn sent(&self) -> Vec<SentMail> {
        match self {
            Self::Fake { sent, .. } => sent.lock().expect("the fake's lock").clone(),
            _ => Vec::new(),
        }
    }

    /// Sends one plain-text message. The log driver writes the whole message at `info`,
    /// so a developer sees exactly what would have left; it never pretends to have sent.
    pub async fn send_text(&self, to_address: &str, to_name: &str, subject: &str, text: &str) -> Result<()> {
        let (from, fake) = match self {
            Self::Log { .. } => {
                tracing::info!(
                    to = to_address,
                    subject,
                    body = text,
                    "mail (log driver: not sent; set MAIL_MAILER=smtp to send)"
                );
                return Ok(());
            }
            Self::Smtp { from, .. } => (from, None),
            Self::Fake { from, sent } => (from, Some(sent)),
        };
        let to = mailbox(to_address, Some(to_name))
            .map_err(|error| Error::msg(format!("`{to_address}` is not an address: {error}")))?;
        if let Some(sent) = fake {
            sent.lock().expect("the fake's lock").push(SentMail {
                to_address: to_address.to_owned(),
                to_name: to_name.to_owned(),
                subject: subject.to_owned(),
                text: text.to_owned(),
            });
            return Ok(());
        }
        let message = Message::builder()
            .from(from.clone())
            .to(to)
            .subject(subject)
            .header(ContentType::TEXT_PLAIN)
            .body(text.to_owned())
            .map_err(|error| Error::msg(format!("the message does not build: {error}")))?;
        let Self::Smtp { transport, .. } = self else {
            unreachable!("the log and fake mailers returned above")
        };
        transport
            .send(message)
            .await
            .map_err(|error| Error::msg(format!("sending mail to {to_address} failed: {error}")))?;
        Ok(())
    }
}

fn mailbox(address: &str, name: Option<&str>) -> std::result::Result<Mailbox, lettre::address::AddressError> {
    Ok(Mailbox::new(
        name.filter(|name| !name.is_empty()).map(str::to_owned),
        address.parse()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        move |key| {
            pairs
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        }
    }

    #[test]
    fn the_defaults_are_the_log_driver() {
        let config = MailConfig::from_vars(vars(&[])).unwrap();
        assert_eq!(config.mailer, "log");
        assert_eq!(config.from_address, "hello@example.com");
        assert!(matches!(Mailer::from_config(&config).unwrap(), Mailer::Log { .. }));
    }

    #[test]
    fn an_unknown_mailer_or_encryption_is_refused_by_name() {
        let error = MailConfig::from_vars(vars(&[("MAIL_MAILER", "resend")])).unwrap_err();
        assert!(error.to_string().contains("MAIL_MAILER"), "{error}");
        let error = MailConfig::from_vars(vars(&[("MAIL_ENCRYPTION", "ssl")])).unwrap_err();
        assert!(error.to_string().contains("MAIL_ENCRYPTION"), "{error}");
        let error = MailConfig::from_vars(vars(&[("MAIL_PORT", "soon")])).unwrap_err();
        assert!(error.to_string().contains("MAIL_PORT"), "{error}");
    }

    #[test]
    fn smtp_without_a_host_is_refused_instead_of_dropping_mail() {
        let error = MailConfig::from_vars(vars(&[("MAIL_MAILER", "smtp")])).unwrap_err();
        assert!(error.to_string().contains("MAIL_HOST"), "{error}");
    }

    #[tokio::test]
    async fn the_fake_remembers_what_it_was_asked_to_send() {
        let mailer = Mailer::fake();
        mailer
            .send_text("jane@example.com", "Jane Doe", "Welcome", "Hi Jane!")
            .await
            .unwrap();
        let sent = mailer.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to_address, "jane@example.com");
        assert_eq!(sent[0].subject, "Welcome");
    }

    #[tokio::test]
    async fn a_bad_recipient_is_an_error_not_a_silent_drop() {
        let mailer = Mailer::fake();
        assert!(mailer.send_text("not-an-address", "Jane", "Hi", "body").await.is_err());
        assert!(mailer.sent().is_empty());
    }
}
