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

// cleanstack:web:start
/// A scratch project directory for `key:generate`, which writes the `.env` of
/// the directory it runs in. Removed by the test that made it.
fn scratch_project() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cleanstack-key-generate-{}", Uuid::now_v7().simple()));
    std::fs::create_dir_all(&dir).expect("the scratch project directory is created");
    dir
}

/// Runs the project binary's `key:generate` in `dir`, as an operator would.
fn key_generate(dir: &std::path::Path) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_axum-clean"))
        .arg("key:generate")
        .current_dir(dir)
        .output()
        .expect("the project binary runs")
}

/// The `APP_KEY` value a `.env` text carries, when it carries exactly one.
fn app_key(env_text: &str) -> String {
    let keys: Vec<&str> = env_text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("APP_KEY="))
        .collect();
    assert_eq!(keys.len(), 1, "exactly one APP_KEY line:\n{env_text}");
    keys[0].trim().trim_matches('"').to_owned()
}

#[test]
fn key_generate_carries_the_references_name_and_is_listed() {
    let cli =
        Cli::try_parse_from(["app", "key:generate"]).unwrap_or_else(|error| panic!("key:generate parses: {error}"));
    assert!(cli.command.is_some(), "key:generate is a command, not the server");
}

#[tokio::test]
async fn list_names_key_generate() {
    let outcome = console::execute(&Config::default(), Command::List).await;
    assert_eq!(outcome.code, 0);
    assert!(
        outcome.stdout.contains("key:generate"),
        "list names key:generate:\n{}",
        outcome.stdout
    );
}

#[test]
fn key_generate_creates_the_env_with_a_fresh_app_key() {
    let dir = scratch_project();

    let output = key_generate(&dir);
    assert!(
        output.status.success(),
        "key:generate succeeds: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let env_text = std::fs::read_to_string(dir.join(".env")).expect("key:generate creates .env");
    let key = app_key(&env_text);
    assert!(
        key.len() >= 32,
        "the generated key is long enough to sign with: {key:?}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn key_generate_replaces_the_key_and_keeps_the_other_variables() {
    let dir = scratch_project();
    std::fs::write(
        dir.join(".env"),
        "APP_NAME=\"Axum Clean\"\nAPP_KEY=the-old-key\nDATABASE_URL=postgres://localhost/app\n",
    )
    .expect("the existing .env is written");

    let output = key_generate(&dir);
    assert!(
        output.status.success(),
        "key:generate succeeds: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let env_text = std::fs::read_to_string(dir.join(".env")).unwrap();
    assert_ne!(app_key(&env_text), "the-old-key", "the key is replaced:\n{env_text}");
    assert!(
        env_text.contains("APP_NAME=\"Axum Clean\""),
        "other variables stay:\n{env_text}"
    );
    assert!(
        env_text.contains("DATABASE_URL=postgres://localhost/app"),
        "other variables stay:\n{env_text}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn key_generate_appends_to_an_env_without_a_key_and_never_repeats_itself() {
    let dir = scratch_project();
    std::fs::write(dir.join(".env"), "APP_ENV=local\n").expect("the existing .env is written");

    assert!(key_generate(&dir).status.success());
    let first = app_key(&std::fs::read_to_string(dir.join(".env")).unwrap());

    assert!(key_generate(&dir).status.success());
    let env_text = std::fs::read_to_string(dir.join(".env")).unwrap();
    assert_ne!(app_key(&env_text), first, "each run generates a new key:\n{env_text}");
    assert!(env_text.contains("APP_ENV=local"), "other variables stay:\n{env_text}");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_env_example_documents_app_key() {
    let example =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/.env.example")).expect(".env.example exists");
    assert!(
        example.lines().any(|line| line.trim_start().starts_with("APP_KEY=")),
        ".env.example documents APP_KEY:\n{example}"
    );
}
// cleanstack:web:end
