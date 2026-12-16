use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::prelude::*;
use sha2::{Digest, Sha256};

use infrastructure::identity::UserModel;

#[singleton]
pub struct ApiTokens;

impl ApiTokens {
    pub fn hash(token: &str) -> String {
        hex::encode(Sha256::digest(token))
    }
}

impl RequestGuard for ApiTokens {
    type User = UserModel;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<UserModel>> {
        let Some(token) = request.bearer_token() else {
            return Ok(None);
        };

        UserModel::first_where(UserModel::api_token.eq(Self::hash(token))).await
    }
}
