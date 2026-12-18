//! Database seeders for local development, run by `db:seed`: the demo users and the
//! admin the Laravel for Rust reference's seeder creates, with the same credentials
//! (`test@example.com` / `password`). The reference's factory makes 35 random users
//! per run; these are deterministic and seeded idempotently by email, so running
//! `db:seed` again neither fails nor duplicates them. Seeded users record no events,
//! as the reference's `without_events` seeder: no welcome emails for demo accounts.
//! Never seed a production database: the password is public knowledge.

use application::identity::ports::PasswordHasher;
use infrastructure::identity::{Argon2PasswordHasher, seed_user_if_absent};
// cleanstack:skip:start
use infrastructure::sales::seed_price_if_absent;
// cleanstack:skip:end
use infrastructure::shared::{Database, Result};

/// What one `db:seed` run inserted; what already existed is not counted.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SeedReport {
    pub users: usize,
    // cleanstack:skip:start
    pub prices: usize,
    // cleanstack:skip:end
}

impl SeedReport {
    /// What `db:seed` prints: what was inserted, and the admin's credentials.
    pub fn describe(&self) -> String {
        #[allow(unused_mut)]
        let mut message = format!(
            "Seeded {} user(s). The admin is test@example.com / {SEED_PASSWORD}.",
            self.users
        );
        // cleanstack:skip:start
        message = format!(
            "Seeded {} user(s) and {} price(s). The admin is test@example.com / {SEED_PASSWORD}.",
            self.users, self.prices
        );
        // cleanstack:skip:end
        message
    }
}

/// The seeded password, for every demo user and the admin. Local development only.
pub const SEED_PASSWORD: &str = "password";

/// Seeds the demo users, the admin, and the example context's data.
pub async fn database(db: &Database) -> Result<SeedReport> {
    let hash = Argon2PasswordHasher
        .hash(SEED_PASSWORD)
        .await
        .map_err(|error| infrastructure::shared::Error::msg(error.to_string()))?;
    let mut report = SeedReport::default();

    for number in 1..=35 {
        let seeded = seed_user_if_absent(
            db,
            &format!("Demo User {number}"),
            &format!("user{number}@example.com"),
            "member",
            hash.as_str(),
        )
        .await?;
        report.users += usize::from(seeded);
    }

    let seeded = seed_user_if_absent(db, "Test User", "test@example.com", "admin", hash.as_str()).await?;
    report.users += usize::from(seeded);

    // cleanstack:skip:start
    for (sku, currency, unit_price_minor) in [
        ("COFFEE-250G", "BRL", 3_490_i64),
        ("COFFEE-250G", "USD", 899),
        ("MUG-01", "BRL", 5_900),
        ("MUG-01", "EUR", 1_450),
        ("FILTER-100", "BRL", 1_290),
    ] {
        let seeded = seed_price_if_absent(db, sku, currency, unit_price_minor).await?;
        report.prices += usize::from(seeded);
    }
    // cleanstack:skip:end

    Ok(report)
}
