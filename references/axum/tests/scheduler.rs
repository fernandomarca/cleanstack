//! The scheduler's tasks against PostgreSQL: the relay delivers what is pending
//! and queues its jobs, the prune deletes what is old, and the loop stops on
//! shutdown. The cadence itself is a pure function, tested beside it in
//! `src/console/schedule.rs`. Gated on `TEST_DATABASE_URL`.

mod support;

use std::time::Duration;

use app::console::schedule::{self, Task};
use infrastructure::broadcast::Broadcaster;
use infrastructure::identity::UserRegisteredV1;
use infrastructure::outbox;
use infrastructure::queue::Queue;
use support::seed_user;
use uuid::Uuid;

#[tokio::test]
async fn the_scheduled_relay_delivers_and_queues_its_jobs() {
    let test = crate::test_db_or_skip!();
    let jane = seed_user(&test.db, "Jane Doe", "jane@example.com", "member").await;
    outbox::record(
        &test.db,
        &UserRegisteredV1 {
            user_id: jane.id,
            by: Uuid::from_u128(1),
        },
    )
    .await
    .unwrap();

    let queue = Queue::memory();
    let report = schedule::run_task(&test.db, &queue, &Broadcaster::log(), Task::Relay)
        .await
        .unwrap();
    assert_eq!(report, "Delivered 1 outbox message(s).");
    let names: Vec<&str> = queue.memory_jobs().iter().map(|job| job.name()).collect();
    assert_eq!(names, ["identity.log_user_event", "users.send_welcome_email"]);

    let report = schedule::run_task(&test.db, &queue, &Broadcaster::log(), Task::Relay)
        .await
        .unwrap();
    assert_eq!(report, "Delivered 0 outbox message(s).");
    test.cleanup().await;
}

#[tokio::test]
async fn the_scheduled_prune_deletes_only_the_old() {
    let test = crate::test_db_or_skip!();
    for (id, age) in [(0x70_u128, "30 days"), (0x71, "1 day")] {
        test.db
            .execute_unprepared(&format!(
                "INSERT INTO outbox_messages \
                 (id, event_type, event_version, aggregate_id, payload, correlation_id, attempts, \
                  last_error, published_at, failed_at, created_at, updated_at) \
                 VALUES ('{}', 'identity.user_registered', 1, '{}', '{{}}', NULL, 0, NULL, \
                         now() - interval '{age}', NULL, now(), now())",
                Uuid::from_u128(id),
                Uuid::from_u128(1)
            ))
            .await
            .unwrap();
    }

    let queue = Queue::memory();
    let report = schedule::run_task(&test.db, &queue, &Broadcaster::log(), Task::Prune)
        .await
        .unwrap();
    assert_eq!(report, "Pruned 1 outbox message(s) and 0 inbox entr(ies).");
    test.cleanup().await;
}

#[tokio::test]
async fn the_scheduler_loop_stops_on_shutdown() {
    let test = crate::test_db_or_skip!();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let scheduler = tokio::spawn(schedule::work(
        test.db.clone(),
        Queue::memory(),
        Broadcaster::log(),
        async move {
            let _ = stopped.await;
        },
    ));
    // Let it tick at least once: the startup relay runs immediately.
    tokio::time::sleep(Duration::from_millis(200)).await;
    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), scheduler)
        .await
        .expect("the scheduler stops on shutdown")
        .unwrap();
    test.cleanup().await;
}
