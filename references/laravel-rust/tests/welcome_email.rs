use infrastructure::identity::SendWelcomeEmail;
use infrastructure::identity::UserModel;
use laravel::mail::{self, Message};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use uuid::Uuid;

#[laravel::test]
async fn registering_a_user_queues_the_welcome_email(app: Application) {
    let admin = create!(UserModel::factory().admin() { email: "admin@example.test" })
        .await
        .unwrap();
    let queue = queue::fake().only::<SendWelcomeEmail>();

    app.post("/api/users")
        .acting_as(&admin)
        .json(json!({
            "name": "Jane Doe",
            "email": "jane@example.com",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        }))
        .await
        .assert_created();

    queue.assert_pushed_times::<SendWelcomeEmail>(1);
    queue.assert_pushed_where::<SendWelcomeEmail>(|job| job.user.email == "jane@example.com");
}

#[laravel::test]
async fn invalid_input_queues_nothing(app: Application) {
    let admin = create!(UserModel::factory().admin() { email: "admin@example.test" })
        .await
        .unwrap();
    let queue = queue::fake().only::<SendWelcomeEmail>();

    app.post("/api/users")
        .acting_as(&admin)
        .json(json!({ "name": "", "email": "invalid" }))
        .await
        .assert_unprocessable();

    queue.assert_not_pushed::<SendWelcomeEmail>();
}

#[laravel::test]
async fn the_job_sends_the_welcome_email(app: Application) -> laravel::Result<()> {
    let user = create!(UserModel::factory() { name: "Jane Doe", email: "jane@example.com" }).await?;
    let mail = mail::fake();

    app.job(SendWelcomeEmail {
        message_id: Uuid::from_u128(1),
        user,
    })
    .await
    .assert_succeeded();

    mail.assert_sent_where::<Message>(|sent| {
        sent.has_to("jane@example.com")
            && sent.subject().starts_with("Welcome")
            && sent.text().is_some_and(|text| text.contains("Jane Doe"))
    });

    Ok(())
}

#[laravel::test]
async fn a_redelivered_message_sends_no_second_email(app: Application) -> laravel::Result<()> {
    let user = create!(UserModel::factory() { email: "jane@example.com" }).await?;
    let mail = mail::fake();
    let job = || SendWelcomeEmail {
        message_id: Uuid::from_u128(7),
        user: user.clone(),
    };

    app.job(job()).await.assert_succeeded();
    app.job(job()).await.assert_succeeded();

    mail.assert_sent_times::<Message>(1);
    app.assert_database_has(
        "inbox_messages",
        json!({ "consumer": "identity.send_welcome_email", "message_id": Uuid::from_u128(7) }),
    )
    .await;

    Ok(())
}
