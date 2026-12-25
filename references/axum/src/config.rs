//! Configuration from the environment, loaded from `.env` when present (ADR 0008).
//! The names mirror the Laravel for Rust reference's `.env.example` where the two
//! frameworks share a setting, so an operator moving between them reads the same
//! file: `DATABASE_URL`, `REDIS_URL`, `QUEUE_CONNECTION`, `BROADCAST_CONNECTION`,
//! `MAIL_*`.

use std::env;
use std::net::SocketAddr;

use infrastructure::broadcast::{Broadcaster, REDIS_CHANNEL};
use infrastructure::mail::MailConfig;
use infrastructure::queue::Queue;

/// What the edge reads from the environment. Contexts add their own settings beside these.
#[derive(Debug, Clone)]
pub struct Config {
    /// The application's name, shown in the API documentation and the welcome email.
    pub name: String,
    /// The environment the application runs in (`APP_ENV`): `local` on a developer's
    /// machine, where `/docs` is served, and anything else (`production` by default)
    /// elsewhere, where it is not — the same rule an API-only Laravel for Rust project
    /// follows (ADR 0006).
    pub env: String,
    // cleanstack:web:start
    /// The application's secret (`APP_KEY`), signing the session cookie. Required
    /// outside `local` and `testing`, and at least 32 characters there
    /// (`key:generate` writes 64): without one, or with a shorter one, the session
    /// endpoints answer `503` (`app_key_unavailable`) rather than sign with a weak
    /// or ephemeral key, as a Laravel application refuses to run keyless in
    /// production. In `local` and `testing` a missing key falls back to an
    /// ephemeral one, so development and the suites need no key ceremony; sessions
    /// simply do not survive a restart.
    pub app_key: Option<String>,
    // cleanstack:web:end
    /// Where the web server listens.
    pub addr: SocketAddr,
    /// The PostgreSQL connection string; `None` until a database is configured, so the
    /// application runs and its health endpoint answers before one exists. The `/api`
    /// routes that need the database answer `503` while it is absent, and the console
    /// commands that need it say so and exit nonzero.
    pub database_url: Option<String>,
    /// Where Redis lives (`REDIS_URL`): the queue's backend and, in a full-stack
    /// project, the session store.
    pub redis_url: String,
    /// Which queue backend dispatches go to (`QUEUE_CONNECTION`): `redis`, or
    /// `memory` for tests and single-process development.
    pub queue_connection: String,
    /// The Redis queue's name (`REDIS_QUEUE`).
    pub queue_name: String,
    /// Which broadcast backend realtime goes through (`BROADCAST_CONNECTION`):
    /// `log`, the default, keeps realtime off and only records broadcasts in
    /// the log; `redis` turns it on over Redis pub/sub at `REDIS_URL`.
    pub broadcast_connection: String,
    /// The `MAIL_*` settings: the log driver by default, SMTP when configured.
    pub mail: MailConfig,
}

impl Config {
    /// Loads `.env` if there is one, then reads the environment.
    pub fn from_env() -> Result<Self, String> {
        let _ = dotenvy::dotenv();
        Self::from_vars(|key| env::var(key).ok())
    }

    fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let set = |key: &str| var(key).filter(|value| !value.trim().is_empty());
        let addr = set("APP_ADDR").unwrap_or_else(|| "127.0.0.1:8000".to_owned());
        let queue_connection = set("QUEUE_CONNECTION").unwrap_or_else(|| "redis".to_owned());
        if queue_connection != "redis" && queue_connection != "memory" {
            return Err(format!(
                "QUEUE_CONNECTION=`{queue_connection}` is not a queue this application has: \
                 use `redis` or `memory`"
            ));
        }
        let broadcast_connection = set("BROADCAST_CONNECTION").unwrap_or_else(|| "log".to_owned());
        if broadcast_connection != "log" && broadcast_connection != "redis" {
            return Err(format!(
                "BROADCAST_CONNECTION=`{broadcast_connection}` is not a broadcaster this application has: \
                 use `log` or `redis`"
            ));
        }
        Ok(Self {
            name: set("APP_NAME").unwrap_or_else(|| "Axum Clean".to_owned()),
            env: set("APP_ENV").unwrap_or_else(|| "production".to_owned()),
            // cleanstack:web:start
            app_key: set("APP_KEY"),
            // cleanstack:web:end
            addr: addr
                .parse()
                .map_err(|_| format!("APP_ADDR=`{addr}` is not an address such as 127.0.0.1:8000"))?,
            database_url: set("DATABASE_URL"),
            redis_url: set("REDIS_URL").unwrap_or_else(|| "redis://127.0.0.1:6379".to_owned()),
            queue_connection,
            queue_name: set("REDIS_QUEUE").unwrap_or_else(|| "default".to_owned()),
            broadcast_connection,
            mail: MailConfig::from_vars(&var).map_err(|error| error.to_string())?,
        })
    }

    /// Whether realtime broadcasting is on (`BROADCAST_CONNECTION=redis`):
    /// the WebSocket endpoints upgrade, and the pages connect. Off, the
    /// endpoints answer `503` and publishing only records in the log.
    pub fn broadcasting_enabled(&self) -> bool {
        self.broadcast_connection == "redis"
    }

    /// Builds the broadcaster this configuration asks for, connecting to
    /// Redis eagerly when realtime is on so a wrong `REDIS_URL` fails at
    /// startup with its name on the error. Every process that runs the relay
    /// or serves sockets builds it this way, so publisher and subscribers
    /// meet on the same deployment-namespaced channel.
    pub async fn broadcaster(&self) -> Result<Broadcaster, String> {
        match self.broadcast_connection.as_str() {
            "redis" => Broadcaster::redis(&self.redis_url, &self.broadcast_channel())
                .await
                .map_err(|error| error.to_string()),
            _ => Ok(Broadcaster::log()),
        }
    }

    /// The Redis pub/sub channel this deployment's broadcasts cross:
    /// namespaced by the database's host and name from `DATABASE_URL`, which
    /// every process of a deployment shares, so two deployments on one Redis
    /// never deliver each other's events. Credentials stay out of it, so
    /// rotating the database password does not split the bus. Without a
    /// database to derive it from, the plain channel.
    fn broadcast_channel(&self) -> String {
        let derived = self.database_url.as_deref().and_then(|url| {
            let (_, rest) = url.split_once("://")?;
            let (authority, path) = rest.split_once('/')?;
            let host = authority.rsplit('@').next().filter(|host| !host.is_empty())?;
            let database = path.split(['?', '/']).next().filter(|database| !database.is_empty())?;
            Some(format!("{REDIS_CHANNEL}:{host}/{database}"))
        });
        derived.unwrap_or_else(|| REDIS_CHANNEL.to_owned())
    }

    /// Whether this is a developer's machine, the only place `/docs` is served.
    pub fn is_local(&self) -> bool {
        self.env == "local"
    }

    // cleanstack:web:start
    /// Whether cookies are `Secure`: everywhere but `local` and `testing`, where
    /// plain HTTP is the point. The session cookie and the CSRF cookie follow
    /// the same rule.
    pub fn secure_cookies(&self) -> bool {
        !matches!(self.env.as_str(), "local" | "testing")
    }

    /// Whether sessions may run: an `APP_KEY` of at least 32 characters is
    /// configured, or this is `local` or `testing`, where an ephemeral signing
    /// key is acceptable (see `app_key`). A shorter key outside those
    /// environments counts as no key at all, so the session endpoints answer
    /// the same `503` (`app_key_unavailable`) as a missing one.
    pub fn sessions_configured(&self) -> bool {
        matches!(self.env.as_str(), "local" | "testing")
            || self.app_key.as_deref().is_some_and(|key| key.chars().count() >= 32)
    }

    // cleanstack:web:end

    /// Builds the queue this configuration asks for, connecting to Redis eagerly so a
    /// wrong `REDIS_URL` fails at startup with its name on the error.
    pub async fn queue(&self) -> Result<Queue, String> {
        match self.queue_connection.as_str() {
            "memory" => Ok(Queue::memory()),
            _ => Queue::redis(&self.redis_url, &self.queue_name)
                .await
                .map_err(|error| error.to_string()),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::from_vars(|_| None).expect("the defaults are valid")
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

    #[test]
    fn defaults_need_no_environment() {
        let config = Config::from_vars(|_| None).unwrap();
        assert_eq!(config.addr.to_string(), "127.0.0.1:8000");
        assert!(config.database_url.is_none());
        // cleanstack:web:start
        assert!(config.app_key.is_none());
        assert!(
            !config.sessions_configured(),
            "production without APP_KEY runs no sessions"
        );
        // cleanstack:web:end
        assert!(!config.is_local(), "docs stay off until APP_ENV=local");
        assert_eq!(config.queue_connection, "redis");
        assert_eq!(config.broadcast_connection, "log", "realtime is off by default");
        assert!(!config.broadcasting_enabled());
        assert_eq!(config.redis_url, "redis://127.0.0.1:6379");
        assert_eq!(config.mail.mailer, "log");
    }

    #[test]
    fn a_bad_address_is_refused_by_name() {
        let error = Config::from_vars(|key| (key == "APP_ADDR").then(|| "nowhere".to_owned())).unwrap_err();
        assert!(error.contains("APP_ADDR"), "{error}");
    }

    #[test]
    fn an_unknown_queue_connection_is_refused_by_name() {
        let error = Config::from_vars(|key| (key == "QUEUE_CONNECTION").then(|| "database".to_owned())).unwrap_err();
        assert!(error.contains("QUEUE_CONNECTION"), "{error}");
    }

    #[test]
    fn an_unknown_broadcast_connection_is_refused_by_name() {
        let error = Config::from_vars(|key| (key == "BROADCAST_CONNECTION").then(|| "pusher".to_owned())).unwrap_err();
        assert!(error.contains("BROADCAST_CONNECTION"), "{error}");
    }

    #[test]
    fn redis_turns_broadcasting_on() {
        let config = Config::from_vars(|key| (key == "BROADCAST_CONNECTION").then(|| "redis".to_owned())).unwrap();
        assert!(config.broadcasting_enabled());
    }

    #[test]
    fn the_broadcast_channel_is_namespaced_by_the_database() {
        let channel = |database_url: Option<&str>| {
            Config::from_vars(|key| match key {
                "DATABASE_URL" => database_url.map(str::to_owned),
                _ => None,
            })
            .unwrap()
            .broadcast_channel()
        };
        assert_eq!(
            channel(Some("postgres://app:secret@db.internal:5432/shop?sslmode=require")),
            "broadcasting:db.internal:5432/shop",
            "host and database name, never the credentials"
        );
        assert_eq!(
            channel(Some("postgres://postgres@127.0.0.1:55432/cleanstack_test_abc")),
            "broadcasting:127.0.0.1:55432/cleanstack_test_abc"
        );
        assert_eq!(channel(None), "broadcasting", "no database, no namespace");
        assert_eq!(channel(Some("not a url")), "broadcasting");
    }

    #[test]
    fn empty_values_count_as_unset() {
        let config = Config::from_vars(|_| Some(String::new())).unwrap();
        assert_eq!(config.name, "Axum Clean");
        assert!(config.database_url.is_none());
    }

    // cleanstack:web:start
    #[test]
    fn a_short_app_key_counts_as_unset_outside_local_and_testing() {
        let with_key = |env: &str, key: String| {
            Config::from_vars(|name| match name {
                "APP_ENV" => Some(env.to_owned()),
                "APP_KEY" => Some(key.clone()),
                _ => None,
            })
            .unwrap()
        };
        assert!(
            !with_key("production", "too-short".to_owned()).sessions_configured(),
            "production with a short APP_KEY runs no sessions"
        );
        assert!(
            !with_key("production", "k".repeat(31)).sessions_configured(),
            "31 characters is still too short"
        );
        assert!(
            with_key("production", "k".repeat(32)).sessions_configured(),
            "32 characters is enough"
        );
        assert!(
            with_key("testing", "too-short".to_owned()).sessions_configured(),
            "testing needs no key ceremony, short key included"
        );
    }
    // cleanstack:web:end
}
