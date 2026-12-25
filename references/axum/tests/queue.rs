//! The queue worker: jobs dispatched to Redis through apalis are executed by
//! `queue:work`'s loop and the worker stops cleanly on shutdown; the memory
//! backend runs the same execution path in-process. The Redis suite is gated on
//! `TEST_REDIS_URL` and `TEST_DATABASE_URL` (see `tests/support`).

mod support;

use std::time::Duration;

use infrastructure::identity::SendWelcomeEmail;
use infrastructure::mail::Mailer;
use infrastructure::queue::{self, Job, JobContext, Queue};
use uuid::Uuid;

fn context(db: &infrastructure::shared::Database, queue: &Queue, mailer: Mailer) -> JobContext {
    JobContext {
        db: db.clone(),
        mailer,
        app_name: "Axum Clean".to_owned(),
        queue: queue.clone(),
        broadcaster: infrastructure::broadcast::Broadcaster::log(),
    }
}

#[tokio::test]
async fn the_memory_worker_executes_and_stops_on_shutdown() {
    let test = crate::test_db_or_skip!();
    let queue = Queue::memory();
    let mailer = Mailer::fake();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let worker = tokio::spawn(queue::work(
        queue.clone(),
        context(&test.db, &queue, mailer.clone()),
        async move {
            let _ = stopped.await;
        },
    ));

    queue
        .dispatch(Job::SendWelcomeEmail(SendWelcomeEmail {
            message_id: Uuid::now_v7(),
            user_id: Uuid::from_u128(3),
            email: "jane@example.com".to_owned(),
            name: "Jane Doe".to_owned(),
            correlation_id: Some("req-memory-1".to_owned()),
        }))
        .await
        .unwrap();

    for _ in 0..100 {
        if mailer.sent().len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(mailer.sent().len(), 1, "the memory worker ran the job");

    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), worker)
        .await
        .expect("the worker stops on shutdown")
        .unwrap()
        .unwrap();
    test.cleanup().await;
}

#[tokio::test]
async fn the_redis_worker_executes_jobs_dispatched_from_another_handle() {
    let test = crate::test_db_or_skip!();
    let redis_url = crate::test_redis_or_skip!();
    // A queue of this test's own, so parallel suites never take each other's jobs.
    let name = format!("test-{}", Uuid::now_v7().simple());
    let dispatching = Queue::redis(&redis_url, &name).await.unwrap();
    let working = Queue::redis(&redis_url, &name).await.unwrap();
    let mailer = Mailer::fake();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let worker = tokio::spawn(queue::work(
        working.clone(),
        context(&test.db, &working, mailer.clone()),
        async move {
            let _ = stopped.await;
        },
    ));

    // Let the worker go idle first: a job dispatched to an idle worker must wake
    // it on the poll interval, not on apalis's 30-second heartbeat.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    dispatching
        .dispatch(Job::SendWelcomeEmail(SendWelcomeEmail {
            message_id: Uuid::now_v7(),
            user_id: Uuid::from_u128(4),
            email: "redis@example.com".to_owned(),
            name: "Redis Doe".to_owned(),
            correlation_id: Some("req-redis-1".to_owned()),
        }))
        .await
        .unwrap();

    for _ in 0..200 {
        if mailer.sent().len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        mailer.sent().len(),
        1,
        "the apalis worker took the job from Redis and ran it"
    );
    assert_eq!(mailer.sent()[0].to_address, "redis@example.com");

    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(10), worker)
        .await
        .expect("the worker stops gracefully on shutdown")
        .unwrap()
        .unwrap();
    test.cleanup().await;
}

// cleanstack:skip:start
#[tokio::test]
async fn a_departed_customers_drafts_are_cancelled_through_the_redis_queue() {
    use application::sales::ports::OrderRepository;
    use domain::sales::{Currency, CustomerId, Order, OrderId, OrderStatus};
    use infrastructure::identity::UserRemovedV1;
    use infrastructure::outbox::{self, RelayOutbox};
    use infrastructure::sales::SeaOrmOrderRepository;

    let test = crate::test_db_or_skip!();
    let redis_url = crate::test_redis_or_skip!();
    let name = format!("test-{}", Uuid::now_v7().simple());
    let queue = Queue::redis(&redis_url, &name).await.unwrap();
    let mailer = Mailer::fake();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let worker = tokio::spawn(queue::work(
        queue.clone(),
        context(&test.db, &queue, mailer),
        async move {
            let _ = stopped.await;
        },
    ));

    let customer = Uuid::from_u128(0x60);
    let orders = SeaOrmOrderRepository::new(test.db.clone());
    let mut draft = Order::draft(
        OrderId::new(Uuid::from_u128(0x61)),
        CustomerId::new(customer),
        Currency::Brl,
    );
    draft.pull_events();
    orders.add(&draft).await.unwrap();

    // Recording the removal dispatches the relay job to Redis after the commit;
    // the worker relays, queues the consumer job, and cancels the draft.
    queue::with_queue(queue.clone(), async {
        outbox::record(
            &test.db,
            &UserRemovedV1 {
                user_id: customer,
                by: Uuid::from_u128(1),
            },
        )
        .await
        .unwrap();
    })
    .await;
    // A relay job by hand too, in case the record dispatch raced the worker start.
    queue
        .dispatch(Job::RelayOutbox(RelayOutbox { correlation_id: None }))
        .await
        .unwrap();

    let mut cancelled = false;
    for _ in 0..200 {
        let order = orders.find(draft.id()).await.unwrap().unwrap();
        if order.status() == OrderStatus::Cancelled {
            cancelled = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(cancelled, "the consumer job cancelled the departed customer's draft");

    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(10), worker)
        .await
        .expect("the worker stops gracefully on shutdown")
        .unwrap()
        .unwrap();
    test.cleanup().await;
}
// cleanstack:skip:end
