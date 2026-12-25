//! The welcome email, end to end: registering queues the relay job, the relay
//! queues the welcome job, and the worker sends through the mailer — once per
//! message, however often it is redelivered. The reference's `welcome_email`
//! suite, on this framework's queue and mail fake. Gated on `TEST_DATABASE_URL`.

mod support;

use infrastructure::identity::SendWelcomeEmail;
use infrastructure::mail::Mailer;
use infrastructure::queue::{self, Job, JobContext, Queue};
use support::seed_user;
use uuid::Uuid;

fn registration(email: &str) -> serde_json::Value {
    serde_json::json!({
        "name": "Jane Doe",
        "email": email,
        "password": "a-secure-password-123",
        "password_confirmation": "a-secure-password-123",
    })
}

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
async fn registering_a_user_queues_the_relay_then_the_welcome_email() {
    let test = crate::test_db_or_skip!();
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let queue = Queue::memory();
    let app = test.app_with_queue(Some(queue.clone()));

    app.post("/api/users", Some(&admin.token), registration("jane@example.com"))
        .await
        .assert_created();

    // The request dispatched the relay job after its commit, carrying the
    // request's correlation id; nothing was delivered inline.
    let jobs = queue.memory_jobs();
    assert_eq!(jobs.len(), 1, "one relay job queued: {jobs:?}");
    assert_eq!(jobs[0].name(), "outbox.relay");
    assert!(jobs[0].correlation_id().is_some(), "the correlation id propagates");

    // The worker runs the relay, which queues the audit listener and the welcome.
    let mailer = Mailer::fake();
    for job in queue.take_memory_jobs() {
        queue::execute(job, &context(&test.db, &queue, mailer.clone()))
            .await
            .unwrap();
    }
    let names: Vec<&str> = queue.memory_jobs().iter().map(Job::name).collect();
    assert_eq!(names, ["identity.log_user_event", "users.send_welcome_email"]);
    let welcome = queue
        .memory_jobs()
        .into_iter()
        .find_map(|job| match job {
            Job::SendWelcomeEmail(job) => Some(job),
            _ => None,
        })
        .expect("the welcome job is queued");
    assert_eq!(welcome.email, "jane@example.com");
    assert!(welcome.correlation_id.is_some(), "request -> outbox -> job");

    for job in queue.take_memory_jobs() {
        queue::execute(job, &context(&test.db, &queue, mailer.clone()))
            .await
            .unwrap();
    }
    let sent = mailer.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].to_address, "jane@example.com");
    assert_eq!(sent[0].subject, "Welcome to Axum Clean");
    assert!(sent[0].text.contains("Jane Doe"), "{}", sent[0].text);

    test.cleanup().await;
}

#[tokio::test]
async fn invalid_input_queues_nothing() {
    let test = crate::test_db_or_skip!();
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let queue = Queue::memory();
    let app = test.app_with_queue(Some(queue.clone()));

    app.post(
        "/api/users",
        Some(&admin.token),
        serde_json::json!({ "name": "", "email": "invalid" }),
    )
    .await
    .assert_invalid(&["name", "email", "password"]);

    assert!(queue.memory_jobs().is_empty(), "a rejected write dispatches nothing");
    test.cleanup().await;
}

#[tokio::test]
async fn a_redelivered_message_sends_no_second_email() {
    let test = crate::test_db_or_skip!();
    let queue = Queue::memory();
    let mailer = Mailer::fake();
    let job = || {
        Job::SendWelcomeEmail(SendWelcomeEmail {
            message_id: Uuid::from_u128(7),
            user_id: Uuid::from_u128(8),
            email: "jane@example.com".to_owned(),
            name: "Jane Doe".to_owned(),
            correlation_id: None,
        })
    };

    queue::execute(job(), &context(&test.db, &queue, mailer.clone()))
        .await
        .unwrap();
    queue::execute(job(), &context(&test.db, &queue, mailer.clone()))
        .await
        .unwrap();

    assert_eq!(mailer.sent().len(), 1, "the inbox remembers the message");
    test.cleanup().await;
}
