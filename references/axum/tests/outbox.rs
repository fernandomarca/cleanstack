//! The outbox and the inbox against PostgreSQL: recording inside the transaction, relaying
//! with a savepoint per message, setting aside what keeps failing, pruning, and consumers
//! running once per message. Gated on `TEST_DATABASE_URL` (see `tests/support`).

mod support;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use application::identity::ports::UserRepository;
use application::ports::{BoxFuture, EventPublisher, UnitOfWork};
use domain::identity::{Email, PasswordHash, Role, User, UserEvent, UserId, UserName};
use infrastructure::Registry;
use infrastructure::identity::{OutboxUserEvents, SeaOrmUserRepository, UserRegisteredV1};
use infrastructure::outbox::{self, Deliver, MAX_ATTEMPTS, OutboxMessage};
use infrastructure::queue::{self, Job, Queue};
use infrastructure::shared::{Database, Error, Result, SeaOrmUnitOfWork, with_correlation_id};
// cleanstack:skip:start
use application::sales::ports::OrderRepository;
use domain::sales::{Currency, CustomerId, Order, OrderId, OrderStatus};
use infrastructure::identity::UserRemovedV1;
use infrastructure::sales::SeaOrmOrderRepository;
// cleanstack:skip:end
use uuid::Uuid;

/// A delivery that records what it was handed instead of delivering it: the relay takes its
/// dispatch through the `Deliver` trait, so tests can watch it without any context.
#[derive(Default)]
struct Recorder {
    messages: Mutex<Vec<OutboxMessage>>,
}

impl Deliver for Recorder {
    fn deliver<'a>(&'a self, message: &'a OutboxMessage) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.messages.lock().unwrap().push(message.clone());
            Ok(())
        })
    }
}

// cleanstack:skip:start
/// Runs every job waiting in a memory queue, the way the worker would.
async fn run_queued(db: &Database, queue: &Queue) {
    let context = infrastructure::queue::JobContext {
        db: db.clone(),
        mailer: infrastructure::mail::Mailer::fake(),
        app_name: "Axum Clean".to_owned(),
        queue: queue.clone(),
        broadcaster: infrastructure::broadcast::Broadcaster::log(),
    };
    for job in queue.take_memory_jobs() {
        queue::execute(job, &context).await.unwrap();
    }
}
// cleanstack:skip:end

fn user(id: u128, email: &str) -> User {
    User::register(
        UserId::new(Uuid::from_u128(id)),
        UserName::parse("Jane Doe").unwrap(),
        Email::parse(email).unwrap(),
        PasswordHash::new("hash".into()),
        Role::Member,
        UserId::new(Uuid::from_u128(1)),
    )
}

/// Stores a message directly, as a publisher that already committed would have left it.
async fn stored(db: &Database, event_type: &str, attempts: i32, published_hours_ago: Option<i64>) -> Uuid {
    let id = Uuid::now_v7();
    let published = match published_hours_ago {
        Some(hours) => format!("now() - interval '{hours} hours'"),
        None => "NULL".to_owned(),
    };
    db.execute_unprepared(&format!(
        "INSERT INTO outbox_messages \
         (id, event_type, event_version, aggregate_id, payload, correlation_id, attempts, \
          last_error, published_at, failed_at, created_at, updated_at) \
         VALUES ('{id}', '{event_type}', 1, '{}', '{{}}', NULL, {attempts}, NULL, \
                 {published}, NULL, now(), now())",
        Uuid::from_u128(1)
    ))
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn events_are_recorded_with_the_aggregate_and_delivered_after_the_commit() {
    let test = crate::test_db_or_skip!();
    let users = SeaOrmUserRepository::new(test.db.clone());
    let events = OutboxUserEvents::new(test.db.clone());
    let unit_of_work = SeaOrmUnitOfWork::new(test.db.clone());

    let mut jane = user(0x40, "jane@example.com");
    let published = jane.pull_events();
    unit_of_work
        .run(Box::pin(async {
            users.add(&jane).await?;
            events.publish(published).await?;
            Ok(())
        }))
        .await
        .unwrap();

    let recorder = Recorder::default();
    assert_eq!(outbox::relay(&test.db, 10, &recorder).await.unwrap(), 1);
    {
        let messages = recorder.messages.lock().unwrap();
        assert_eq!(messages[0].event_type, "identity.user_registered");
        assert_eq!(messages[0].event_version, 1, "the contract version is recorded");
        assert_eq!(messages[0].aggregate_id, Uuid::from_u128(0x40));
        let event: UserRegisteredV1 = messages[0].read().unwrap();
        assert_eq!(event.user_id, Uuid::from_u128(0x40));
    }

    assert_eq!(
        outbox::relay(&test.db, 10, &recorder).await.unwrap(),
        0,
        "a delivered message is not delivered again"
    );
    test.cleanup().await;
}

#[tokio::test]
async fn a_rolled_back_write_records_no_event() {
    let test = crate::test_db_or_skip!();
    let events = OutboxUserEvents::new(test.db.clone());
    let unit_of_work = SeaOrmUnitOfWork::new(test.db.clone());

    let result: std::result::Result<(), _> = unit_of_work
        .run(Box::pin(async {
            events
                .publish(vec![UserEvent::Registered {
                    user_id: UserId::new(Uuid::from_u128(0x41)),
                    by: UserId::new(Uuid::from_u128(1)),
                }])
                .await?;
            Err(application::ApplicationError::EmailTaken)
        }))
        .await;
    assert!(result.is_err());

    let recorder = Recorder::default();
    assert_eq!(outbox::relay(&test.db, 10, &recorder).await.unwrap(), 0);
    test.cleanup().await;
}

#[tokio::test]
async fn messages_carry_the_correlation_id_of_the_work_that_recorded_them() {
    let test = crate::test_db_or_skip!();
    let events = OutboxUserEvents::new(test.db.clone());

    with_correlation_id("req-correlation-1".to_owned(), async {
        events
            .publish(vec![UserEvent::Registered {
                user_id: UserId::new(Uuid::from_u128(0x42)),
                by: UserId::new(Uuid::from_u128(1)),
            }])
            .await
            .unwrap();
    })
    .await;

    let recorder = Recorder::default();
    outbox::relay(&test.db, 10, &recorder).await.unwrap();
    assert_eq!(
        recorder.messages.lock().unwrap()[0].correlation_id.as_deref(),
        Some("req-correlation-1")
    );
    test.cleanup().await;
}

#[tokio::test]
async fn the_registry_delivers_identity_events() {
    let test = crate::test_db_or_skip!();
    let users = SeaOrmUserRepository::new(test.db.clone());
    users.add(&user(0x43, "jane@example.com")).await.unwrap();
    outbox::record(
        &test.db,
        &UserRegisteredV1 {
            user_id: Uuid::from_u128(0x43),
            by: Uuid::from_u128(1),
        },
    )
    .await
    .unwrap();

    // Delivery queues the audit listener and the welcome email instead of running
    // them in the relay.
    let queue = Queue::memory();
    let registry = Registry::new(test.db.clone(), infrastructure::broadcast::Broadcaster::log());
    let delivered = queue::with_queue(queue.clone(), outbox::relay(&test.db, 10, &registry))
        .await
        .unwrap();
    assert_eq!(delivered, 1);
    let names: Vec<&str> = queue.memory_jobs().iter().map(Job::name).collect();
    assert_eq!(names, ["identity.log_user_event", "users.send_welcome_email"]);
    assert_eq!(outbox::relay(&test.db, 10, &registry).await.unwrap(), 0);
    test.cleanup().await;
}

/// Fails its first message after writing a user, delivers the rest: the relay's savepoint
/// must drop that write and still deliver what follows.
struct FailFirst {
    db: Database,
    failed: AtomicBool,
}

impl Deliver for FailFirst {
    fn deliver<'a>(&'a self, _message: &'a OutboxMessage) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if !self.failed.swap(true, Ordering::SeqCst) {
                SeaOrmUserRepository::new(self.db.clone())
                    .add(&user(0x44, "doomed@example.com"))
                    .await
                    .map_err(|error| Error::msg(error.to_string()))?;
                return Err(Error::msg("delivery exploded"));
            }
            Ok(())
        })
    }
}

#[tokio::test]
async fn a_failed_delivery_rolls_back_its_writes_and_the_relay_moves_on() {
    let test = crate::test_db_or_skip!();
    stored(&test.db, "identity.user_registered", 0, None).await;
    stored(&test.db, "identity.user_updated", 0, None).await;

    let delivery = FailFirst {
        db: test.db.clone(),
        failed: AtomicBool::new(false),
    };
    assert_eq!(
        outbox::relay(&test.db, 10, &delivery).await.unwrap(),
        1,
        "the second message still delivers"
    );

    let users = SeaOrmUserRepository::new(test.db.clone());
    assert!(
        users.find(UserId::new(Uuid::from_u128(0x44))).await.unwrap().is_none(),
        "the failed delivery's write rolled back with its savepoint"
    );

    // The failed message is pending again with one attempt spent; the relay retries it.
    let recorder = Recorder::default();
    assert_eq!(outbox::relay(&test.db, 10, &recorder).await.unwrap(), 1);
    assert_eq!(recorder.messages.lock().unwrap()[0].attempts, 1);
    test.cleanup().await;
}

#[tokio::test]
async fn a_message_that_keeps_failing_is_set_aside_until_retried() {
    let test = crate::test_db_or_skip!();
    let registry = Registry::new(test.db.clone(), infrastructure::broadcast::Broadcaster::log());
    let id = stored(&test.db, "no-such-context.event_sent", MAX_ATTEMPTS - 1, None).await;

    assert_eq!(outbox::relay(&test.db, 10, &registry).await.unwrap(), 0);
    assert_eq!(
        outbox::relay(&test.db, 10, &registry).await.unwrap(),
        0,
        "set aside: the relay leaves it alone"
    );

    assert_eq!(outbox::retry(&test.db, Some(id)).await.unwrap(), 1);
    let recorder = Recorder::default();
    assert_eq!(
        outbox::relay(&test.db, 10, &recorder).await.unwrap(),
        1,
        "back in line after the retry, attempts reset"
    );
    assert_eq!(recorder.messages.lock().unwrap()[0].attempts, 0);
    test.cleanup().await;
}

#[tokio::test]
async fn pruning_deletes_only_messages_delivered_before_the_cutoff() {
    let test = crate::test_db_or_skip!();
    stored(&test.db, "identity.user_registered", 0, Some(240)).await;
    stored(&test.db, "identity.user_registered", 0, Some(24)).await;
    stored(&test.db, "identity.user_registered", 0, None).await;

    let cutoff = jiff::Timestamp::from_second(jiff::Timestamp::now().as_second() - 168 * 3600).unwrap();
    assert_eq!(outbox::prune(&test.db, cutoff).await.unwrap(), 1);

    let recorder = Recorder::default();
    assert_eq!(
        outbox::relay(&test.db, 10, &recorder).await.unwrap(),
        1,
        "the pending message survived the prune"
    );
    test.cleanup().await;
}

#[tokio::test]
async fn the_inbox_runs_a_consumer_once_per_message() {
    let test = crate::test_db_or_skip!();
    let message_id = Uuid::now_v7();
    let runs = Mutex::new(0);

    for expected in [true, false] {
        let ran = infrastructure::inbox::once(
            &test.db,
            "test.consumer",
            message_id,
            Box::pin(async {
                *runs.lock().unwrap() += 1;
                Ok(())
            }),
        )
        .await
        .unwrap();
        assert_eq!(ran, expected);
    }
    assert_eq!(*runs.lock().unwrap(), 1);

    // A failed run rolls its claim back, so the retry runs the work again.
    let other = Uuid::now_v7();
    let failed = infrastructure::inbox::once(
        &test.db,
        "test.consumer",
        other,
        Box::pin(async { Err(Error::msg("consumer exploded")) }),
    )
    .await;
    assert!(failed.is_err());
    let ran = infrastructure::inbox::once(&test.db, "test.consumer", other, Box::pin(async { Ok(()) }))
        .await
        .unwrap();
    assert!(ran, "the claim rolled back with the failure");

    // Pruning forgets claims older than the cutoff, and only those.
    test.db
        .execute_unprepared(
            "INSERT INTO inbox_messages (consumer, message_id, processed_at) \
             VALUES ('test.consumer', '00000000-0000-7000-8000-0000000000aa', \
                     now() - interval '240 hours')",
        )
        .await
        .unwrap();
    let cutoff = jiff::Timestamp::from_second(jiff::Timestamp::now().as_second() - 168 * 3600).unwrap();
    assert_eq!(infrastructure::inbox::prune(&test.db, cutoff).await.unwrap(), 1);

    test.cleanup().await;
}

// cleanstack:skip:start
#[tokio::test]
async fn a_departed_customers_drafts_are_cancelled_once() {
    let test = crate::test_db_or_skip!();
    let customer = Uuid::from_u128(0x50);
    let orders = SeaOrmOrderRepository::new(test.db.clone());
    let mut draft = Order::draft(
        OrderId::new(Uuid::from_u128(0x51)),
        CustomerId::new(customer),
        Currency::Brl,
    );
    draft.pull_events();
    orders.add(&draft).await.unwrap();

    outbox::record(
        &test.db,
        &UserRemovedV1 {
            user_id: customer,
            by: Uuid::from_u128(1),
        },
    )
    .await
    .unwrap();

    // The relay queues sales' reaction as a job; the draft stands until it runs.
    let queue = Queue::memory();
    let registry = Registry::new(test.db.clone(), infrastructure::broadcast::Broadcaster::log());
    let delivered = queue::with_queue(queue.clone(), outbox::relay(&test.db, 10, &registry))
        .await
        .unwrap();
    assert_eq!(delivered, 1);
    let names: Vec<&str> = queue.memory_jobs().iter().map(Job::name).collect();
    assert!(
        names.contains(&"sales.cancel_drafts_of_departed_customer"),
        "the consumer job is queued: {names:?}"
    );
    let standing = orders.find(draft.id()).await.unwrap().unwrap();
    assert_eq!(
        standing.status(),
        OrderStatus::Draft,
        "nothing runs inline in the relay"
    );

    run_queued(&test.db, &queue).await;
    let cancelled = orders.find(draft.id()).await.unwrap().unwrap();
    assert_eq!(cancelled.status(), OrderStatus::Cancelled);

    // The cancellation recorded its own event and dispatched its relay after the
    // job's commit; the next relay delivers that one.
    let delivered = queue::with_queue(queue.clone(), outbox::relay(&test.db, 10, &registry))
        .await
        .unwrap();
    assert_eq!(delivered, 1);
    run_queued(&test.db, &queue).await;
    assert_eq!(outbox::relay(&test.db, 10, &registry).await.unwrap(), 0);

    // Redelivering the removal changes nothing: the job runs again, but the inbox
    // remembers the message, so no second cancellation event is recorded.
    test.db
        .execute_unprepared(
            "UPDATE outbox_messages SET published_at = NULL \
             WHERE event_type = 'identity.user_removed'",
        )
        .await
        .unwrap();
    let delivered = queue::with_queue(queue.clone(), outbox::relay(&test.db, 10, &registry))
        .await
        .unwrap();
    assert_eq!(delivered, 1);
    run_queued(&test.db, &queue).await;
    assert_eq!(
        outbox::relay(&test.db, 10, &registry).await.unwrap(),
        0,
        "no second cancellation event was recorded"
    );

    test.cleanup().await;
}
// cleanstack:skip:end
