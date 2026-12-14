use laravel::hash::{self, Password};
use laravel::http::{Created, NoContent};
use laravel::model::update;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::str;
use laravel::validation::{ValidRequest, invalid};
use serde::Serialize;
use utoipa::ToSchema;

use crate::http::guards::ApiTokens;
use crate::http::openapi::{ErrorResponse, ValidationErrorResponse};
use infrastructure::identity::UserModel;

/// The credentials to exchange for a token.
#[laravel::input]
#[validate(anyone)]
#[derive(ToSchema)]
pub struct NewToken {
    #[transform(lowercase)]
    #[validate(required, email)]
    #[schema(format = Email)]
    email: String,
    #[validate(required)]
    #[schema(value_type = String, format = Password)]
    password: Password,
}

/// A new API token. It is shown only once: only its hash is stored.
#[derive(Serialize, ToSchema)]
pub struct IssuedToken {
    token: String,
}

/// Issue an API token
///
/// Replaces the user's previous token. Five failed attempts per email and IP lock the endpoint for a minute.
#[utoipa::path(
    post,
    path = "/api/tokens",
    operation_id = "tokens.store",
    tag = "tokens",
    request_body = NewToken,
    responses(
        (status = 201, description = "Token issued", body = IssuedToken),
        (status = 422, description = "Invalid credentials", body = ValidationErrorResponse),
        (status = 429, description = "Too many failed attempts", body = ErrorResponse),
    )
)]
pub async fn store(input: ValidRequest<NewToken>) -> laravel::Result<Created<IssuedToken>> {
    let limit = Limit::per_minute(5);
    let key = format!("api-token:{}|{}", input.email, input.request().ip());

    rate_limit::check(&key, limit).await??;

    let Some(mut user) = find_by_credentials(&input.email, &input.password).await? else {
        rate_limit::hit(&key, limit).await?;
        invalid!(email => "These credentials do not match our records.");
    };

    rate_limit::clear(&key).await?;

    let token = str::random(40);
    update!(user {
        api_token: ApiTokens::hash(&token)
    })
    .await?;

    Ok(Created(IssuedToken { token }))
}

/// Revoke the current API token
#[utoipa::path(
    delete,
    path = "/api/tokens",
    operation_id = "tokens.destroy",
    tag = "tokens",
    security(("bearer" = [])),
    responses(
        (status = 204, description = "Token revoked"),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
    )
)]
pub async fn destroy(Authenticated(mut user): Authenticated<UserModel>) -> laravel::Result<NoContent> {
    update!(user {
        api_token: None::<String>
    })
    .await?;

    Ok(NoContent)
}

async fn find_by_credentials(email: &str, password: &Password) -> laravel::Result<Option<UserModel>> {
    let Some(user) = UserModel::first_where(UserModel::email.eq(email)).await? else {
        // Hash anyway so a missing account takes as long as a wrong password...
        hash::make(password).await?;
        return Ok(None);
    };

    Ok(hash::check(password, &user.password).await.then_some(user))
}
