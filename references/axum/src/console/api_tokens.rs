//! `user:token`: issue an API token from the console, the way the Laravel for Rust
//! reference does — for the seeded admin's first token, or a user who lost theirs.

use infrastructure::identity::SeaOrmApiTokens;
use infrastructure::shared::Database;
use rand::distr::{Alphanumeric, SampleString};

use crate::http::guards::ApiTokens;

use super::Outcome;

/// Generate a new API token for a user, replacing any previous one. Only the hash is
/// stored; the token itself is printed once, here.
pub async fn issue(db: &Database, email: &str) -> Outcome {
    let tokens = SeaOrmApiTokens::new(db.clone());
    let user = match tokens.user_by_email(&email.to_lowercase()).await {
        Ok(Some(user)) => user,
        Ok(None) => return Outcome::error(format!("No user found with email `{email}`.")),
        Err(error) => return Outcome::error(error.to_string()),
    };

    let token = Alphanumeric.sample_string(&mut rand::rng(), 40);
    match tokens.set_token_hash(user.id, Some(&ApiTokens::hash(&token))).await {
        Ok(true) => Outcome::lines([
            "API token generated. Store it now: it won't be shown again.".to_owned(),
            token,
        ]),
        Ok(false) => Outcome::error(format!("No user found with email `{email}`.")),
        Err(error) => Outcome::error(error.to_string()),
    }
}
