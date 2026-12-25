//! Realtime broadcasting (ADR 0008 phase 4): the private channels and who may
//! subscribe to them, the wire protocol the WebSocket endpoints speak, and the
//! publisher/subscriber the outbox delivery publishes through and the edge
//! subscribes with. It lives in infrastructure, beside the queue and the
//! mailer, so an API-only project carries it too: the bearer-authenticated
//! endpoint needs no session, page or Node. The channel rules mirror the
//! Laravel for Rust reference's `src/routes/channels.rs`; there is no Pusher
//! protocol and no presence, the subscription is authorized on the already
//! authenticated socket itself.
//!
//! Three backends share the event type, as the queue's two share the job
//! types. Log (`BROADCAST_CONNECTION=log`, the default) is realtime off:
//! publishing only records in the log and there is nothing to subscribe to, so
//! the endpoints answer `503`. Redis (`BROADCAST_CONNECTION=redis`) carries
//! events over Redis pub/sub at `REDIS_URL`, so an event published by the
//! process running the outbox relay reaches subscribers connected to another
//! process; a publish Redis refuses is an error, so the relay retries instead
//! of the event vanishing. The pub/sub channel is namespaced per deployment
//! (the configuration derives it from `DATABASE_URL`, which every process of
//! a deployment shares), so two deployments on one Redis — staging beside
//! production, say — never deliver each other's events. Memory keeps events
//! in this process, for tests. Delivery is at-least-once, as with the jobs: a
//! relay retry may publish an event twice.

use std::fmt;
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use futures_core::Stream;
use redis::AsyncCommands;
use redis::aio::{ConnectionManager, PubSubStream};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::shared::{Error, Result};

/// The channel every authenticated user may subscribe to: the identity
/// events (`UserCreated`, `UserUpdated`, `UserRemoved`) are broadcast here.
pub const USERS_CHANNEL: &str = "private-users";

// cleanstack:skip:start
/// The channel a customer's order events are broadcast on.
pub fn orders_channel(customer_id: Uuid) -> String {
    format!("private-orders.{customer_id}")
}
// cleanstack:skip:end

/// Whether the authenticated user may subscribe to `channel`, the rules of
/// the reference's `channels.rs`: any authenticated user follows `users`; a
/// customer follows their own channel and admins may follow anyone's. An
/// unknown or malformed channel is denied the same way, without revealing
/// whether it exists.
pub fn authorize(channel: &str, user_id: Uuid, is_admin: bool) -> bool {
    if channel == USERS_CHANNEL {
        return true;
    }
    // cleanstack:skip:start
    if let Some(customer) = channel
        .strip_prefix("private-orders.")
        .and_then(|customer| customer.parse::<Uuid>().ok())
    {
        return customer == user_id || is_admin;
    }
    // cleanstack:skip:end
    // In a generated project the example rule above stays out, and these are
    // the parameters a project's own channel rules will read.
    let _ = (user_id, is_admin);
    false
}

/// One broadcast: the channel it goes to, the event's name and its payload.
/// This is also the envelope Redis pub/sub carries between processes, and
/// the `data` is the framework event serialized as it stands — the payloads
/// match the reference's, with no email or name in them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BroadcastEvent {
    pub channel: String,
    pub event: String,
    pub data: Value,
}

impl BroadcastEvent {
    /// The event `event` on `channel`, carrying `data` serialized.
    pub fn new(channel: impl Into<String>, event: impl Into<String>, data: impl Serialize) -> Result<Self> {
        Ok(Self {
            channel: channel.into(),
            event: event.into(),
            data: serde_json::to_value(data)
                .map_err(|error| Error::msg(format!("serializing the broadcast payload failed: {error}")))?,
        })
    }
}

/// What a client sends over the socket, as a JSON text frame.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Subscribe { channel: String },
    Unsubscribe { channel: String },
    Ping,
}

impl ClientMessage {
    /// Reads one client frame; anything that is not a known message — broken
    /// JSON, an unknown `type`, a missing channel — is `None`, and the
    /// endpoint answers `invalid_message` and keeps the socket open.
    pub fn parse(frame: &str) -> Option<Self> {
        serde_json::from_str(frame).ok()
    }
}

/// What the server sends over the socket, as a JSON text frame.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Subscribed {
        channel: String,
    },
    Unsubscribed {
        channel: String,
    },
    SubscriptionError {
        channel: String,
        code: &'static str,
    },
    Pong,
    Error {
        code: &'static str,
    },
    Event {
        channel: String,
        event: String,
        data: Value,
    },
}

impl ServerMessage {
    /// The subscription was accepted (again, if it already was: subscribing
    /// twice is idempotent and delivers once).
    pub fn subscribed(channel: impl Into<String>) -> Self {
        Self::Subscribed {
            channel: channel.into(),
        }
    }

    pub fn unsubscribed(channel: impl Into<String>) -> Self {
        Self::Unsubscribed {
            channel: channel.into(),
        }
    }

    /// The subscription was refused: unknown, malformed or not this user's
    /// channel, all answered the same `forbidden`.
    pub fn subscription_error(channel: impl Into<String>) -> Self {
        Self::SubscriptionError {
            channel: channel.into(),
            code: "forbidden",
        }
    }

    /// A client frame that was not a known message; the socket stays open.
    pub fn invalid_message() -> Self {
        Self::Error {
            code: "invalid_message",
        }
    }

    /// A broadcast on its way to a subscriber of its channel.
    pub fn event(event: BroadcastEvent) -> Self {
        Self::Event {
            channel: event.channel,
            event: event.event,
            data: event.data,
        }
    }

    /// The frame as it goes over the socket.
    pub fn to_frame(&self) -> String {
        serde_json::to_string(self).expect("a server message always serializes")
    }
}

/// The Redis pub/sub channel broadcasts cross when the configuration names no
/// deployment namespace (no `DATABASE_URL` to derive one from), envelope
/// included; subscribers filter by the channels their socket subscribed to.
pub const REDIS_CHANNEL: &str = "broadcasting";

/// How many events a memory subscriber may fall behind before the oldest
/// are dropped for it, as a slow socket's are.
const MEMORY_CAPACITY: usize = 256;

/// The broadcaster events are published through and sockets subscribe with:
/// log (realtime off), Redis pub/sub, or this process's memory.
#[derive(Clone)]
pub struct Broadcaster {
    backend: Backend,
}

#[derive(Clone)]
enum Backend {
    Log,
    Memory(MemoryBus),
    Redis(RedisBus),
}

impl fmt::Debug for Broadcaster {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.backend {
            Backend::Log => formatter.write_str("Broadcaster::Log"),
            Backend::Memory(_) => formatter.write_str("Broadcaster::Memory"),
            Backend::Redis(_) => formatter.write_str("Broadcaster::Redis"),
        }
    }
}

impl Broadcaster {
    /// Realtime off (`BROADCAST_CONNECTION=log`, the default): publishing
    /// only records in the log, as the application behaved before phase 4.
    pub fn log() -> Self {
        Self { backend: Backend::Log }
    }

    /// A broadcaster in this process's memory, for tests and single-process
    /// development.
    pub fn memory() -> Self {
        Self {
            backend: Backend::Memory(MemoryBus::default()),
        }
    }

    /// The Redis pub/sub broadcaster at `url` (`REDIS_URL`), publishing and
    /// subscribing on `channel`: the deployment's namespace, so another
    /// deployment sharing the Redis is never heard. Connecting is eager, so
    /// a wrong `REDIS_URL` fails at startup with its name on the error, not
    /// on the first publish.
    pub async fn redis(url: &str, channel: &str) -> Result<Self> {
        let client = redis::Client::open(url)
            .map_err(|error| Error::msg(format!("connecting to Redis for broadcasting failed: {error}")))?;
        let publisher = ConnectionManager::new(client.clone())
            .await
            .map_err(|error| Error::msg(format!("connecting to Redis for broadcasting failed: {error}")))?;
        Ok(Self {
            backend: Backend::Redis(RedisBus {
                client,
                publisher,
                channel: channel.to_owned(),
            }),
        })
    }

    /// Whether realtime is on: with the log backend the endpoints answer
    /// `503` (`broadcast_unavailable`) instead of upgrading.
    pub fn enabled(&self) -> bool {
        !matches!(self.backend, Backend::Log)
    }

    /// Which backend this is, for startup logs: `log`, `memory` or `redis`.
    pub fn connection(&self) -> &'static str {
        match &self.backend {
            Backend::Log => "log",
            Backend::Memory(_) => "memory",
            Backend::Redis(_) => "redis",
        }
    }

    /// Publishes the event to its channel's subscribers, in this process or
    /// any other. With Redis on, a publish Redis refuses is an error, so
    /// the outbox delivery that published it fails and the relay retries.
    pub async fn publish(&self, event: BroadcastEvent) -> Result<()> {
        match &self.backend {
            Backend::Log => {
                tracing::info!(
                    channel = %event.channel,
                    event = %event.event,
                    data = %event.data,
                    "broadcast (log connection: realtime is off)"
                );
                Ok(())
            }
            Backend::Memory(memory) => {
                memory.publish(event);
                Ok(())
            }
            Backend::Redis(redis) => {
                let envelope = serde_json::to_string(&event)
                    .map_err(|error| Error::msg(format!("serializing the broadcast envelope failed: {error}")))?;
                let mut publisher = redis.publisher.clone();
                publisher
                    .publish::<_, _, ()>(&redis.channel, envelope)
                    .await
                    .map_err(|error| Error::msg(format!("publishing the broadcast to Redis failed: {error}")))?;
                Ok(())
            }
        }
    }

    /// A subscription to every broadcast, for one socket to filter by the
    /// channels it subscribed to. `None` with realtime off: there is
    /// nothing to subscribe to. Events published in sequence arrive in
    /// sequence.
    pub async fn subscribe(&self) -> Result<Option<Subscription>> {
        match &self.backend {
            Backend::Log => Ok(None),
            Backend::Memory(memory) => Ok(Some(Subscription {
                source: Source::Memory(memory.subscribe()),
            })),
            Backend::Redis(redis) => {
                let mut pubsub =
                    redis.client.get_async_pubsub().await.map_err(|error| {
                        Error::msg(format!("subscribing to Redis for broadcasting failed: {error}"))
                    })?;
                pubsub
                    .subscribe(&redis.channel)
                    .await
                    .map_err(|error| Error::msg(format!("subscribing to Redis for broadcasting failed: {error}")))?;
                Ok(Some(Subscription {
                    source: Source::Redis(Box::new(pubsub.into_on_message())),
                }))
            }
        }
    }

    /// The events a memory broadcaster was asked to publish, oldest first:
    /// how a test asserts what a delivery broadcast. Empty for the others.
    pub fn memory_events(&self) -> Vec<BroadcastEvent> {
        match &self.backend {
            Backend::Memory(memory) => memory.snapshot(),
            _ => Vec::new(),
        }
    }
}

/// One socket's ear on the broadcaster: every broadcast, in the sequence
/// they were published, for the socket to filter by its own subscriptions.
pub struct Subscription {
    source: Source,
}

enum Source {
    Memory(broadcast::Receiver<BroadcastEvent>),
    Redis(Box<PubSubStream>),
}

impl Subscription {
    /// The next broadcast, or `None` when the source is gone (the Redis
    /// connection ended), which ends the socket. A memory subscriber that
    /// fell too far behind skips what it missed and carries on, as a slow
    /// socket loses events rather than blocking the publisher.
    pub async fn recv(&mut self) -> Option<BroadcastEvent> {
        match &mut self.source {
            Source::Memory(receiver) => loop {
                match receiver.recv().await {
                    Ok(event) => return Some(event),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            },
            Source::Redis(stream) => loop {
                let message = poll_fn(|context| Pin::new(&mut **stream).poll_next(context)).await?;
                let Ok(envelope) = message.get_payload::<String>() else {
                    continue;
                };
                if let Ok(event) = serde_json::from_str(&envelope) {
                    return Some(event);
                }
            },
        }
    }
}

#[derive(Clone)]
struct RedisBus {
    client: redis::Client,
    publisher: ConnectionManager,
    /// The deployment-namespaced pub/sub channel every broadcast crosses.
    channel: String,
}

/// Broadcasts waiting in this process, with the subscribers' wake-up, and
/// the record of what was published that tests assert on.
#[derive(Clone, Default)]
struct MemoryBus {
    inner: Arc<MemoryInner>,
}

struct MemoryInner {
    sender: broadcast::Sender<BroadcastEvent>,
    published: Mutex<Vec<BroadcastEvent>>,
}

impl Default for MemoryInner {
    fn default() -> Self {
        Self {
            sender: broadcast::channel(MEMORY_CAPACITY).0,
            published: Mutex::new(Vec::new()),
        }
    }
}

impl MemoryBus {
    fn publish(&self, event: BroadcastEvent) {
        self.inner
            .published
            .lock()
            .expect("the memory bus lock is never poisoned")
            .push(event.clone());
        // No subscribers is not a failure: the event simply reaches nobody,
        // as a Redis publish with no subscriber does.
        let _ = self.inner.sender.send(event);
    }

    fn subscribe(&self) -> broadcast::Receiver<BroadcastEvent> {
        self.inner.sender.subscribe()
    }

    fn snapshot(&self) -> Vec<BroadcastEvent> {
        self.inner
            .published
            .lock()
            .expect("the memory bus lock is never poisoned")
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn any_authenticated_user_may_subscribe_to_users() {
        assert!(authorize("private-users", Uuid::now_v7(), false));
        assert!(authorize("private-users", Uuid::now_v7(), true));
    }

    // cleanstack:skip:start
    #[test]
    fn only_the_customer_and_admins_may_subscribe_to_an_orders_channel() {
        let customer = Uuid::now_v7();
        let channel = orders_channel(customer);
        assert!(authorize(&channel, customer, false), "the customer themselves");
        assert!(authorize(&channel, Uuid::now_v7(), true), "an admin");
        assert!(!authorize(&channel, Uuid::now_v7(), false), "another customer");
    }
    // cleanstack:skip:end

    #[test]
    fn unknown_and_malformed_channels_are_denied() {
        let user = Uuid::now_v7();
        for channel in [
            "users",
            "private-admins",
            // cleanstack:skip:start
            "private-orders",
            "private-orders.",
            "private-orders.not-a-uuid",
            // cleanstack:skip:end
            "private-users.extra",
            "",
        ] {
            assert!(
                !authorize(channel, user, true),
                "{channel:?} is denied even to an admin"
            );
        }
    }

    #[test]
    fn client_frames_parse_and_the_rest_is_invalid() {
        assert_eq!(
            ClientMessage::parse(r#"{"type":"subscribe","channel":"private-users"}"#),
            Some(ClientMessage::Subscribe {
                channel: "private-users".to_owned()
            })
        );
        assert_eq!(
            ClientMessage::parse(r#"{"type":"unsubscribe","channel":"private-users"}"#),
            Some(ClientMessage::Unsubscribe {
                channel: "private-users".to_owned()
            })
        );
        assert_eq!(ClientMessage::parse(r#"{"type":"ping"}"#), Some(ClientMessage::Ping));
        for frame in [
            "not json",
            r#"{"type":"presence","channel":"private-users"}"#,
            r#"{"type":"subscribe"}"#,
            r#"{"channel":"private-users"}"#,
            "[]",
        ] {
            assert_eq!(ClientMessage::parse(frame), None, "{frame} is invalid");
        }
    }

    #[test]
    fn server_frames_have_the_contracts_shape() {
        assert_eq!(
            ServerMessage::subscribed("private-users").to_frame(),
            r#"{"type":"subscribed","channel":"private-users"}"#
        );
        assert_eq!(
            ServerMessage::unsubscribed("private-users").to_frame(),
            r#"{"type":"unsubscribed","channel":"private-users"}"#
        );
        assert_eq!(
            ServerMessage::subscription_error("private-users").to_frame(),
            r#"{"type":"subscription_error","channel":"private-users","code":"forbidden"}"#
        );
        assert_eq!(ServerMessage::Pong.to_frame(), r#"{"type":"pong"}"#);
        assert_eq!(
            ServerMessage::invalid_message().to_frame(),
            r#"{"type":"error","code":"invalid_message"}"#
        );
        let event = BroadcastEvent::new("private-users", "UserCreated", json!({ "user_id": "u" })).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&ServerMessage::event(event).to_frame()).unwrap(),
            json!({
                "type": "event",
                "channel": "private-users",
                "event": "UserCreated",
                "data": { "user_id": "u" },
            })
        );
    }

    #[tokio::test]
    async fn the_log_backend_is_off_and_only_records() {
        let broadcaster = Broadcaster::log();
        assert!(!broadcaster.enabled());
        assert_eq!(broadcaster.connection(), "log");
        assert!(broadcaster.subscribe().await.unwrap().is_none());
        broadcaster
            .publish(BroadcastEvent::new(USERS_CHANNEL, "UserCreated", json!({})).unwrap())
            .await
            .unwrap();
        assert!(broadcaster.memory_events().is_empty());
    }

    #[tokio::test]
    async fn memory_delivers_in_publish_order_to_each_subscriber() {
        let broadcaster = Broadcaster::memory();
        assert!(broadcaster.enabled());
        let mut first = broadcaster.subscribe().await.unwrap().unwrap();
        let mut second = broadcaster.subscribe().await.unwrap().unwrap();
        for name in ["UserCreated", "UserUpdated"] {
            broadcaster
                .publish(BroadcastEvent::new(USERS_CHANNEL, name, json!({ "n": name })).unwrap())
                .await
                .unwrap();
        }
        for subscription in [&mut first, &mut second] {
            assert_eq!(subscription.recv().await.unwrap().event, "UserCreated");
            assert_eq!(subscription.recv().await.unwrap().event, "UserUpdated");
        }
        assert_eq!(broadcaster.memory_events().len(), 2);
    }

    /// Redis pub/sub across two broadcasters — the relay process publishing,
    /// the edge process subscribed — gated on the test Redis, as the queue
    /// and session suites are.
    #[tokio::test]
    async fn redis_carries_events_between_broadcasters() {
        let Ok(url) = std::env::var("TEST_REDIS_URL") else {
            println!("skipping: TEST_REDIS_URL is not set");
            return;
        };
        // A channel of this test's own, as a deployment's namespace is: the
        // shared test Redis carries other suites' broadcasts too.
        let channel = format!("broadcasting-test-{}", Uuid::now_v7());
        let publisher = Broadcaster::redis(&url, &channel).await.unwrap();
        let subscriber = Broadcaster::redis(&url, &channel).await.unwrap();
        assert!(publisher.enabled());
        assert_eq!(publisher.connection(), "redis");
        let mut subscription = subscriber.subscribe().await.unwrap().unwrap();
        let user_id = Uuid::now_v7();
        publisher
            .publish(
                BroadcastEvent::new(
                    USERS_CHANNEL,
                    "UserCreated",
                    json!({ "user_id": user_id, "created_by": user_id }),
                )
                .unwrap(),
            )
            .await
            .unwrap();
        // On this test's own channel, the event that arrives is this one.
        loop {
            let event = tokio::time::timeout(std::time::Duration::from_secs(5), subscription.recv())
                .await
                .expect("the event arrives")
                .expect("the subscription stays open");
            if event.data["user_id"] == json!(user_id) {
                assert_eq!(event.channel, USERS_CHANNEL);
                assert_eq!(event.event, "UserCreated");
                break;
            }
        }
    }
}
