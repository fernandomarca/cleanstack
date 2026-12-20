//! The web user pages, the counterpart of the reference's
//! `http::handlers::users`: the same use cases the `/api` units call,
//! rendered as Inertia pages for the signed-in session and redirected
//! `303` back to the index after a mutation, flashing the reference's
//! toast for the index to show once. A validation failure redirects back
//! to the form with the `errors` prop and a forbidden or missing user
//! renders the `Error` page (see `http::inertia::web_errors`). Guests
//! never reach these handlers — the `SessionUser` extractor redirects
//! them to the login page first.

use application::identity::{GetUserQuery, ListUsersQuery, RemoveUserCommand};
use axum::extract::State;
use axum::response::Response;
use serde_json::{Map, json};
use tower_sessions::Session;

use crate::AppState;
use crate::http::ResourceId;
use crate::http::actor::{SessionUser, actor};
use crate::http::errors::{HttpError, OrHttp};
use crate::http::handlers::api::identity::users::handlers::{ChangedUser, NewUser, UserFilters};
use crate::http::inertia::{self, Inertia, redirect_after_mutation};
use crate::http::pagination::{PaginatedResponse, current_page};
use crate::http::validation::{Validated, ValidatedQuery};
use crate::use_cases;

const PER_PAGE: u64 = 10;

pub async fn index(
    State(state): State<AppState>,
    SessionUser(user): SessionUser,
    inertia: Inertia,
    ValidatedQuery(filters): ValidatedQuery<UserFilters>,
) -> Result<Response, HttpError> {
    let db = state.require_db()?;
    let page = use_cases::identity::list_users(db)
        .execute(
            &actor(&user),
            ListUsersQuery {
                search: filters.search.clone(),
                page: current_page(filters.page.as_deref()),
                per_page: PER_PAGE,
            },
        )
        .await
        .or_http()?;

    let appends: Vec<(&str, &str)> = filters
        .search
        .as_deref()
        .filter(|term| !term.is_empty())
        .map(|term| vec![("search", term)])
        .unwrap_or_default();
    let users = PaginatedResponse::new(page, "/users", &appends);

    let mut props = Map::new();
    props.insert("users".to_owned(), json!(users));
    props.insert("filters".to_owned(), json!(filters));
    inertia.render(&state, Some(&user), "Users/Index", props).await
}

pub async fn create(
    State(state): State<AppState>,
    SessionUser(user): SessionUser,
    inertia: Inertia,
) -> Result<Response, HttpError> {
    inertia.render(&state, Some(&user), "Users/Create", Map::new()).await
}

pub async fn store(
    State(state): State<AppState>,
    SessionUser(user): SessionUser,
    session: Session,
    Validated(input): Validated<NewUser>,
) -> Result<Response, HttpError> {
    let db = state.require_db()?;
    let registered = use_cases::identity::register_user(db)
        .execute(&actor(&user), input.into_command())
        .await
        .or_http()?;

    inertia::flash(&session, "toast", format!("User {} registered.", registered.name)).await?;
    Ok(redirect_after_mutation("/users"))
}

pub async fn edit(
    State(state): State<AppState>,
    SessionUser(user): SessionUser,
    inertia: Inertia,
    ResourceId(id): ResourceId,
) -> Result<Response, HttpError> {
    let db = state.require_db()?;
    let edited = use_cases::identity::get_user(db)
        .execute(&actor(&user), GetUserQuery { user_id: id })
        .await
        .or_http()?;

    let mut props = Map::new();
    props.insert("user".to_owned(), json!(edited));
    inertia.render(&state, Some(&user), "Users/Edit", props).await
}

pub async fn update(
    State(state): State<AppState>,
    SessionUser(user): SessionUser,
    session: Session,
    ResourceId(id): ResourceId,
    Validated(input): Validated<ChangedUser>,
) -> Result<Response, HttpError> {
    let db = state.require_db()?;
    let updated = use_cases::identity::update_user(db)
        .execute(&actor(&user), input.into_command(id))
        .await
        .or_http()?;

    inertia::flash(&session, "toast", format!("User {} updated.", updated.name)).await?;
    Ok(redirect_after_mutation("/users"))
}

pub async fn destroy(
    State(state): State<AppState>,
    SessionUser(user): SessionUser,
    session: Session,
    ResourceId(id): ResourceId,
) -> Result<Response, HttpError> {
    let db = state.require_db()?;
    let removed = use_cases::identity::remove_user(db)
        .execute(
            &actor(&user),
            RemoveUserCommand {
                user_id: id,
                expected_version: None,
            },
        )
        .await
        .or_http()?;

    inertia::flash(&session, "toast", format!("User {} removed.", removed.name)).await?;
    Ok(redirect_after_mutation("/users"))
}
