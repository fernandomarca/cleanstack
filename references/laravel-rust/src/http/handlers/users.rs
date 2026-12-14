use application::identity::{GetUserQuery, RemoveUserCommand};
use infrastructure::identity::UserModel;
use laravel::inertia::{self, Page as InertiaPage, props};
use laravel::prelude::*;
use uuid::Uuid;

use crate::http::actor::actor;
use crate::http::errors::OrHttp;
use crate::http::handlers::api::identity::users::handlers::{ChangedUser, NewUser, UserFilters, search};
use crate::use_cases;

#[laravel::auth::page(home)]
pub async fn index(
    Authenticated(user): Authenticated<UserModel>,
    Query(filters): Query<UserFilters>,
) -> laravel::Result<InertiaPage> {
    let users = search(&user, &filters).await?;

    Ok(inertia::render("Users/Index", props! { users, filters }))
}

pub async fn create() -> InertiaPage {
    inertia::render("Users/Create", props! {})
}

pub async fn store(
    Authenticated(user): Authenticated<UserModel>,
    Valid(input): Valid<NewUser>,
) -> laravel::Result<Redirect> {
    let registered = use_cases::identity::register_user()
        .execute(&actor(&user), input.into_command())
        .await
        .or_http()?;

    inertia::flash("toast", format!("User {} registered.", registered.name))?;

    Ok(redirect!(index))
}

pub async fn edit(
    Authenticated(user): Authenticated<UserModel>,
    Params(id): Params<Uuid>,
) -> laravel::Result<InertiaPage> {
    let edited = use_cases::identity::get_user()
        .execute(&actor(&user), GetUserQuery { user_id: id })
        .await
        .or_http()?;

    Ok(inertia::render("Users/Edit", props! { user => edited }))
}

pub async fn update(
    Authenticated(user): Authenticated<UserModel>,
    Params(id): Params<Uuid>,
    Valid(input): Valid<ChangedUser>,
) -> laravel::Result<Redirect> {
    let updated = use_cases::identity::update_user()
        .execute(&actor(&user), input.into_command(id))
        .await
        .or_http()?;

    inertia::flash("toast", format!("User {} updated.", updated.name))?;

    Ok(redirect!(index))
}

pub async fn destroy(
    Authenticated(user): Authenticated<UserModel>,
    Params(id): Params<Uuid>,
) -> laravel::Result<Redirect> {
    let removed = use_cases::identity::remove_user()
        .execute(
            &actor(&user),
            RemoveUserCommand {
                user_id: id,
                expected_version: None,
            },
        )
        .await
        .or_http()?;

    inertia::flash("toast", format!("User {} removed.", removed.name))?;

    Ok(redirect!(index))
}
