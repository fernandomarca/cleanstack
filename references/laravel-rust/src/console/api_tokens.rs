use laravel::console::{Console, command};
use laravel::model::update;
use laravel::str;

use crate::http::guards::ApiTokens;
use infrastructure::identity::UserModel;

/// Generate a new API token for a user, replacing any previous one.
#[command("user:token")]
async fn issue_api_token(
    /// The email of the user who receives the token.
    email: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(mut user) = UserModel::first_where(UserModel::email.eq(email.to_lowercase())).await? else {
        console.error(format!("No user found with email `{email}`."));

        return Ok(1);
    };

    let token = str::random(40);

    update!(user {
        api_token: ApiTokens::hash(&token)
    })
    .await?;

    console.success("API token generated. Store it now: it won't be shown again.");
    console.line(token);

    Ok(0)
}
