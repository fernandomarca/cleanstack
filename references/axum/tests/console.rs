//! The console commands against PostgreSQL: migrate, seed, issue a token, relay,
//! retry and prune, with the reference's names, output and exit codes. Gated on
//! `TEST_DATABASE_URL` (see `tests/support`); the help and the missing-database
//! error need no database and always run.

mod support;

use app::config::Config;
use app::console::{self, Cli, Command};
use clap::Parser;
use support::seed_user;
use uuid::Uuid;

#[test]
fn the_commands_carry_the_references_names() {
    for (argv, expected) in [
        (vec!["app", "migrate"], "migrate"),
        (vec!["app", "migrate:rollback"], "migrate:rollback"),
        (vec!["app", "db:seed"], "db:seed"),
        (vec!["app", "user:token", "a@b.c"], "user:token"),
        (vec!["app", "outbox:relay"], "outbox:relay"),
        (vec!["app", "outbox:retry"], "outbox:retry"),
        (vec!["app", "outbox:prune"], "outbox:prune"),
        (vec!["app", "queue:work"], "queue:work"),
        (vec!["app", "schedule:work"], "schedule:work"),
        (vec!["app", "list"], "list"),
    ] {
        let cli = Cli::try_parse_from(&argv).unwrap_or_else(|error| panic!("{argv:?}: {error}"));
        assert!(cli.command.is_some(), "{argv:?} parses as {expected}");
    }
    // No command means serve HTTP, as today.
    assert!(Cli::try_parse_from(["app"]).unwrap().command.is_none());
    // The reference's arguments keep their defaults.
    let cli = Cli::try_parse_from(["app", "outbox:relay"]).unwrap();
    assert!(matches!(cli.command, Some(Command::OutboxRelay { limit: 500 })));
    let cli = Cli::try_parse_from(["app", "outbox:prune"]).unwrap();
    assert!(matches!(cli.command, Some(Command::OutboxPrune { days: 7 })));
    let cli = Cli::try_parse_from(["app", "migrate", "--force"]).unwrap();
    assert!(matches!(cli.command, Some(Command::Migrate { force: true })));
}

#[tokio::test]
async fn list_prints_the_help_and_a_missing_database_fails_clearly() {
    let config = Config::default();
    let outcome = console::execute(&config, Command::List).await;
    assert_eq!(outcome.code, 0);
    for name in [
        "migrate",
        "db:seed",
        "user:token",
        "outbox:relay",
        "queue:work",
        "schedule:work",
    ] {
        assert!(outcome.stdout.contains(name), "list names {name}:\n{}", outcome.stdout);
    }

    let outcome = console::execute(&config, Command::Migrate { force: false }).await;
    assert_eq!(outcome.code, 1);
    assert!(outcome.stderr.contains("DATABASE_URL"), "{}", outcome.stderr);
}

#[tokio::test]
async fn migrate_seed_and_token_work_against_a_real_database() {
    let test = crate::test_db_or_skip!();
    let config = test.config();

    // The scratch database arrives migrated; migrating again is a no-op success,
    // and a rollback plus a migrate round-trips the last migration.
    let outcome = console::execute(&config, Command::Migrate { force: true }).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "Migrations applied.\n");

    let outcome = console::execute(&config, Command::MigrateRollback { step: 1 }).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "Rolled back 1 migration(s).\n");
    let outcome = console::execute(&config, Command::Migrate { force: false }).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);

    // Seeding creates the admin and the demo users, and runs again without
    // duplicating them.
    let outcome = console::execute(&config, Command::DbSeed).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(outcome.stdout.contains("test@example.com"), "{}", outcome.stdout);
    let seeded_again = console::execute(&config, Command::DbSeed).await;
    assert_eq!(seeded_again.code, 0, "{}", seeded_again.stderr);
    assert!(
        seeded_again.stdout.contains("Seeded 0 user(s)"),
        "the second seed inserts nobody: {}",
        seeded_again.stdout
    );

    // The seeded admin signs in with the seeded password and receives a token.
    let outcome = console::execute(
        &config,
        Command::UserToken {
            email: "test@example.com".to_owned(),
        },
    )
    .await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let mut lines = outcome.stdout.lines();
    assert_eq!(
        lines.next(),
        Some("API token generated. Store it now: it won't be shown again.")
    );
    let token = lines.next().expect("the token prints once");
    assert_eq!(token.len(), 40);
    let app = test.app();
    app.get_as("/api/users", token).await.assert_ok();

    // An unknown email fails with the reference's words and a nonzero code.
    let outcome = console::execute(
        &config,
        Command::UserToken {
            email: "nobody@example.com".to_owned(),
        },
    )
    .await;
    assert_eq!(outcome.code, 1);
    assert_eq!(outcome.stderr, "No user found with email `nobody@example.com`.\n");

    test.cleanup().await;
}

#[tokio::test]
async fn the_outbox_commands_relay_retry_and_prune() {
    let test = crate::test_db_or_skip!();
    let config = test.config();
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;

    // A registration through the API records a message; with no queue on the edge
    // it waits for the console relay, which delivers it.
    let app = test.app();
    let admin_token = {
        let outcome = console::execute(
            &config,
            Command::UserToken {
                email: "admin@example.test".to_owned(),
            },
        )
        .await;
        outcome.stdout.lines().nth(1).unwrap().to_owned()
    };
    app.post(
        "/api/users",
        Some(&admin_token),
        serde_json::json!({
            "name": "Jane Doe",
            "email": "jane@example.com",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        }),
    )
    .await
    .assert_created();

    let outcome = console::execute(&config, Command::OutboxRelay { limit: 500 }).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "Delivered 1 outbox message(s).\n");
    let outcome = console::execute(&config, Command::OutboxRelay { limit: 500 }).await;
    assert_eq!(outcome.stdout, "Delivered 0 outbox message(s).\n");

    // A set-aside message goes back in line with retry, by id and in bulk.
    let failed_id = Uuid::now_v7();
    test.db
        .execute_unprepared(&format!(
            "INSERT INTO outbox_messages \
             (id, event_type, event_version, aggregate_id, payload, correlation_id, attempts, \
              last_error, published_at, failed_at, created_at, updated_at) \
             VALUES ('{failed_id}', 'identity.user_updated', 1, '{}', \
                     '{{\"user_id\": \"{}\", \"by\": \"{}\"}}', NULL, 10, 'boom', NULL, now(), now(), now())",
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(1)
        ))
        .await
        .unwrap();
    let outcome = console::execute(&config, Command::OutboxRetry { id: Some(failed_id) }).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "Queued 1 outbox message(s) for delivery again.\n");
    let outcome = console::execute(&config, Command::OutboxRelay { limit: 500 }).await;
    assert_eq!(outcome.stdout, "Delivered 1 outbox message(s).\n");

    // Pruning keeps the recently delivered and deletes the old, outbox and inbox.
    test.db
        .execute_unprepared(
            "UPDATE outbox_messages SET published_at = now() - interval '30 days' \
             WHERE event_type = 'identity.user_registered'",
        )
        .await
        .unwrap();
    test.db
        .execute_unprepared(
            "INSERT INTO inbox_messages (consumer, message_id, processed_at) \
             VALUES ('test.consumer', '00000000-0000-7000-8000-0000000000bb', \
                     now() - interval '30 days')",
        )
        .await
        .unwrap();
    let outcome = console::execute(&config, Command::OutboxPrune { days: 7 }).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "Pruned 1 outbox message(s) and 1 inbox entr(ies).\n");

    let outcome = console::execute(&config, Command::OutboxPrune { days: -1 }).await;
    assert_eq!(outcome.code, 1);
    assert!(outcome.stderr.contains("--days"), "{}", outcome.stderr);

    test.cleanup().await;
}
