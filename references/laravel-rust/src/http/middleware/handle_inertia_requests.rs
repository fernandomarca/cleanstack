use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde::Serialize;

use infrastructure::identity::UserModel;

#[derive(Serialize)]
struct AuthUser {
    id: String,
    name: String,
    email: String,
    is_admin: bool,
}

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<UserModel> = request.user().await?;
        let user = user.map(|user| AuthUser {
            id: user.id.to_string(),
            is_admin: user.is_admin(),
            name: user.name,
            email: user.email,
        });

        Ok(props! {
            auth => props! { user },
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
