//! Server-side sessions (ADR 0008 phase 3): `tower-sessions` middleware over a Redis
//! store, the counterpart of the Laravel for Rust reference's session guard. The
//! cookie carries only the signed session id — signed with a key derived from
//! `APP_KEY`, so a tampered value names no session at all — and the record itself
//! (the signed-in user's id) lives in Redis under `REDIS_URL`, the same Redis the
//! queue uses, so logout ends the session for every replica at once and a session
//! survives a restart of this process. The store is written here rather than taken
//! from `tower-sessions-redis-store`: that crate brings the `fred` client, while the
//! queue already speaks to Redis through the `redis` crate (apalis), and one Redis
//! client family per application is enough. It connects lazily on first use, so
//! building the router never needs a runtime or a reachable Redis; requests without
//! a session cookie never touch the store at all.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use rand::distr::{Alphanumeric, SampleString};
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::{AsyncCommands, ExistenceCheck, SetExpiry, SetOptions};
use sha2::{Digest, Sha512};
use time::OffsetDateTime;
use tokio::sync::OnceCell;
use tower_sessions::cookie::{Key, SameSite};
use tower_sessions::service::SignedCookie;
use tower_sessions::session::{Id, Record};
use tower_sessions::{Expiry, SessionManagerLayer, session_store};

use crate::config::Config;

/// The session cookie's name, as a Laravel application names its own after itself
/// rather than the framework's default.
pub const SESSION_COOKIE: &str = "cleanstack_session";

/// The session key the signed-in user's id is stored under.
pub const USER_ID_KEY: &str = "user_id";

/// How long a session lives without activity, the reference's 120-minute lifetime.
const SESSION_LIFETIME_MINUTES: i64 = 120;

/// The session middleware for this configuration: the Redis store at
/// `config.redis_url`, a cookie signed from `APP_KEY` (an ephemeral key while none
/// is configured, which only `local` and `testing` ever sign sessions with — the
/// session endpoints refuse elsewhere, see `Config::sessions_configured`), `HttpOnly`
/// and `SameSite=Lax` as the reference's cookie, and `Secure` outside `local` and
/// `testing`, where plain HTTP is the point.
pub fn session_layer(config: &Config) -> SessionManagerLayer<RedisSessionStore, SignedCookie> {
    SessionManagerLayer::new(RedisSessionStore::new(&config.redis_url))
        .with_name(SESSION_COOKIE)
        .with_http_only(true)
        .with_same_site(SameSite::Lax)
        .with_secure(!matches!(config.env.as_str(), "local" | "testing"))
        .with_expiry(Expiry::OnInactivity(time::Duration::minutes(SESSION_LIFETIME_MINUTES)))
        .with_signed(signing_key(config.app_key.as_deref()))
}

/// The cookie signing key: SHA-512 of `APP_KEY`, the 64 bytes the signer wants from
/// a secret of any length, or 64 random characters when no key is configured.
fn signing_key(app_key: Option<&str>) -> Key {
    let bytes: Vec<u8> = match app_key {
        Some(app_key) => Sha512::digest(app_key).to_vec(),
        None => Alphanumeric.sample_string(&mut rand::rng(), 64).into_bytes(),
    };
    Key::try_from(&bytes[..]).expect("64 bytes sign a cookie")
}

/// Sessions in Redis, one JSON record per session under a `session:` prefix, expiring
/// with the record. The connection is the `redis` crate's reconnecting manager,
/// opened on the first session operation rather than at startup.
#[derive(Clone)]
pub struct RedisSessionStore {
    client: Arc<Result<redis::Client, String>>,
    connection: Arc<OnceCell<ConnectionManager>>,
}

impl RedisSessionStore {
    pub fn new(redis_url: &str) -> Self {
        Self {
            client: Arc::new(redis::Client::open(redis_url).map_err(|error| error.to_string())),
            connection: Arc::new(OnceCell::new()),
        }
    }

    async fn connection(&self) -> session_store::Result<ConnectionManager> {
        let client = match &*self.client {
            Ok(client) => client,
            Err(error) => return Err(session_store::Error::Backend(error.clone())),
        };
        self.connection
            .get_or_try_init(|| async {
                // A session operation is on a request's path: fail it in seconds,
                // not after the manager's full reconnection schedule.
                let config = ConnectionManagerConfig::new()
                    .set_number_of_retries(2)
                    .set_connection_timeout(Some(Duration::from_secs(5)))
                    .set_response_timeout(Some(Duration::from_secs(5)));
                ConnectionManager::new_with_config(client.clone(), config).await
            })
            .await
            .cloned()
            .map_err(|error| session_store::Error::Backend(error.to_string()))
    }

    fn key(id: &Id) -> String {
        format!("session:{id}")
    }

    /// Writes the record with its expiry; with `only_new`, refuses an id that is
    /// already taken and answers `false`, so `create` can pick another.
    async fn write(&self, record: &Record, only_new: bool) -> session_store::Result<bool> {
        let mut connection = self.connection().await?;
        let value = serde_json::to_string(record).map_err(|error| session_store::Error::Encode(error.to_string()))?;
        let mut options =
            SetOptions::default().with_expiration(SetExpiry::EXAT(record.expiry_date.unix_timestamp().max(0) as u64));
        if only_new {
            options = options.conditional_set(ExistenceCheck::NX);
        }
        let written: Option<String> = connection
            .set_options(Self::key(&record.id), value, options)
            .await
            .map_err(|error| session_store::Error::Backend(error.to_string()))?;
        Ok(written.is_some())
    }
}

impl fmt::Debug for RedisSessionStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("RedisSessionStore").finish_non_exhaustive()
    }
}

#[async_trait]
impl tower_sessions::SessionStore for RedisSessionStore {
    async fn create(&self, record: &mut Record) -> session_store::Result<()> {
        // Session ids are random; a collision retries with a fresh one rather than
        // overwriting whoever holds the id.
        while !self.write(record, true).await? {
            record.id = Id::default();
        }
        Ok(())
    }

    async fn save(&self, record: &Record) -> session_store::Result<()> {
        self.write(record, false).await?;
        Ok(())
    }

    async fn load(&self, session_id: &Id) -> session_store::Result<Option<Record>> {
        let mut connection = self.connection().await?;
        let value: Option<String> = connection
            .get(Self::key(session_id))
            .await
            .map_err(|error| session_store::Error::Backend(error.to_string()))?;
        let Some(value) = value else {
            return Ok(None);
        };
        let record: Record =
            serde_json::from_str(&value).map_err(|error| session_store::Error::Decode(error.to_string()))?;
        // Redis expires the key with the record; this holds the line if a record
        // outlives its expiry some other way.
        Ok((record.expiry_date > OffsetDateTime::now_utc()).then_some(record))
    }

    async fn delete(&self, session_id: &Id) -> session_store::Result<()> {
        let mut connection = self.connection().await?;
        connection
            .del::<_, ()>(Self::key(session_id))
            .await
            .map_err(|error| session_store::Error::Backend(error.to_string()))
    }
}
