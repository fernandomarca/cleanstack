use application::identity::{
    GetUserQuery, ListUsersQuery, RegisterUserCommand, RemoveUserCommand, UpdateUserCommand, UserOutput, UserSummary,
};
use infrastructure::identity::UserModel;
use laravel::hash::Password;
use laravel::http::{Created, NoContent};
use laravel::pagination::{self, Paginator};
use laravel::prelude::*;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::http::actor::actor;
use crate::http::errors::OrHttp;
use crate::http::openapi::{CodedErrorResponse, ErrorResponse, PaginatedResponse, ValidationErrorResponse};
use crate::http::pagination::to_paginator;
use crate::use_cases;

/// List users
///
/// Ten users per page, ordered by name. `search` matches names and emails, ignoring case.
#[utoipa::path(
    get,
    path = "/api/users",
    operation_id = "users.index",
    tag = "users",
    security(("bearer" = [])),
    params(
        ("search" = Option<String>, Query, description = "Part of a name or email, up to 100 characters"),
        ("page" = Option<u64>, Query, description = "Page number, from 1"),
    ),
    responses(
        (status = 200, description = "One page of users", body = PaginatedResponse<UserSummary>),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
    )
)]
pub async fn index(
    Authenticated(user): Authenticated<UserModel>,
    Query(filters): Query<UserFilters>,
) -> laravel::Result<Json<Paginator<UserSummary>>> {
    Ok(Json(search(&user, &filters).await?))
}

/// Register a user
///
/// Admins only.
#[utoipa::path(
    post,
    path = "/api/users",
    operation_id = "users.store",
    tag = "users",
    security(("bearer" = [])),
    request_body = NewUser,
    responses(
        (status = 201, description = "User registered", body = UserOutput),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 403, description = "Only admins register users (`forbidden`)", body = CodedErrorResponse),
        (status = 422, description = "Invalid input or email already taken", body = ValidationErrorResponse),
    )
)]
pub async fn store(
    Authenticated(user): Authenticated<UserModel>,
    Valid(input): Valid<NewUser>,
) -> laravel::Result<Created<UserOutput>> {
    let registered = use_cases::identity::register_user()
        .execute(&actor(&user), input.into_command())
        .await
        .or_http()?;

    Ok(Created(registered))
}

#[laravel::query]
pub struct VersionCheck {
    /// The version the client last saw; omit to skip the check.
    pub expected_version: Option<u64>,
}

/// Show a user
///
/// Any signed-in user, as for the list.
#[utoipa::path(
    get,
    path = "/api/users/{user}",
    operation_id = "users.show",
    tag = "users",
    security(("bearer" = [])),
    params(("user" = Uuid, Path, description = "The user's id")),
    responses(
        (status = 200, description = "The user, with its version", body = UserOutput),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 404, description = "No user has this id (`not_found`)", body = CodedErrorResponse),
    )
)]
pub async fn show(
    Authenticated(user): Authenticated<UserModel>,
    Params(id): Params<Uuid>,
) -> laravel::Result<Json<UserOutput>> {
    let shown = use_cases::identity::get_user()
        .execute(&actor(&user), GetUserQuery { user_id: id })
        .await
        .or_http()?;

    Ok(Json(shown))
}

/// Update a user
///
/// Admins only. The email stays unique, and no admin takes away their own admin role.
#[utoipa::path(
    put,
    path = "/api/users/{user}",
    operation_id = "users.update",
    tag = "users",
    security(("bearer" = [])),
    params(("user" = Uuid, Path, description = "The user's id")),
    request_body = ChangedUser,
    responses(
        (status = 200, description = "The user, at its new version", body = UserOutput),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 403, description = "Not an admin (`forbidden`), or demoting oneself (`identity.cannot_demote_self`)", body = CodedErrorResponse),
        (status = 404, description = "No user has this id (`not_found`)", body = CodedErrorResponse),
        (status = 409, description = "Stale `expected_version` (`conflict.stale_version`)", body = CodedErrorResponse),
        (status = 422, description = "Invalid input, or an email already taken", body = ValidationErrorResponse),
    )
)]
pub async fn update(
    Authenticated(user): Authenticated<UserModel>,
    Params(id): Params<Uuid>,
    Valid(input): Valid<ChangedUser>,
) -> laravel::Result<Json<UserOutput>> {
    let updated = use_cases::identity::update_user()
        .execute(&actor(&user), input.into_command(id))
        .await
        .or_http()?;

    Ok(Json(updated))
}

/// Remove a user
///
/// Admins only, and never themselves.
#[utoipa::path(
    delete,
    path = "/api/users/{user}",
    operation_id = "users.destroy",
    tag = "users",
    security(("bearer" = [])),
    params(
        ("user" = Uuid, Path, description = "The user's id"),
        ("expected_version" = Option<u64>, Query, description = "The version the client last saw; omit to skip the check"),
    ),
    responses(
        (status = 204, description = "User removed"),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 403, description = "Not an admin (`forbidden`), or removing oneself (`identity.cannot_remove_self`)", body = CodedErrorResponse),
        (status = 404, description = "No user has this id (`not_found`)", body = CodedErrorResponse),
        (status = 409, description = "Stale `expected_version` (`conflict.stale_version`)", body = CodedErrorResponse),
    )
)]
pub async fn destroy(
    Authenticated(user): Authenticated<UserModel>,
    Params(id): Params<Uuid>,
    Query(check): Query<VersionCheck>,
) -> laravel::Result<NoContent> {
    use_cases::identity::remove_user()
        .execute(
            &actor(&user),
            RemoveUserCommand {
                user_id: id,
                expected_version: check.expected_version,
            },
        )
        .await
        .or_http()?;

    Ok(NoContent)
}

const PER_PAGE: u64 = 10;

#[laravel::query]
#[derive(Serialize)]
pub struct UserFilters {
    #[validate(max_length(100))]
    pub search: Option<String>,
}

/// A user to register. Only admins may register users.
#[laravel::input]
#[validate(authenticated)]
#[derive(ToSchema)]
pub struct NewUser {
    #[validate(required, max_length(255))]
    #[schema(max_length = 255)]
    pub name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    #[schema(format = Email, max_length = 255)]
    pub email: String,
    #[validate(required, password, confirmed)]
    #[schema(value_type = String, format = Password)]
    pub password: Password,
    /// Must repeat `password`; the `confirmed` rule above checks it.
    #[serde(default)]
    #[schema(value_type = String, format = Password)]
    pub password_confirmation: Option<Password>,
    /// `admin` or `member` (the default).
    #[validate(one_of(["admin", "member"]))]
    pub role: Option<String>,
}

impl NewUser {
    pub fn into_command(self) -> RegisterUserCommand {
        RegisterUserCommand {
            name: self.name,
            email: self.email,
            password: self.password.as_str().to_owned(),
            role: self.role,
        }
    }
}

/// A user's new values: all of them, as `PUT` replaces the user. Only admins may change users.
#[laravel::input]
#[validate(authenticated)]
#[derive(ToSchema)]
pub struct ChangedUser {
    #[validate(required, max_length(255))]
    #[schema(max_length = 255)]
    pub name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    #[schema(format = Email, max_length = 255)]
    pub email: String,
    /// `admin` or `member`.
    #[validate(required, one_of(["admin", "member"]))]
    pub role: String,
    /// The version the client last saw; omit to skip the check.
    pub expected_version: Option<u64>,
}

impl ChangedUser {
    pub fn into_command(self, user_id: Uuid) -> UpdateUserCommand {
        UpdateUserCommand {
            user_id,
            name: self.name,
            email: self.email,
            role: self.role,
            expected_version: self.expected_version,
        }
    }
}

/// Runs the list use case and renders its page with the framework's pagination links.
pub async fn search(user: &UserModel, filters: &UserFilters) -> laravel::Result<Paginator<UserSummary>> {
    let page = use_cases::identity::list_users()
        .execute(
            &actor(user),
            ListUsersQuery {
                search: filters.search.clone(),
                page: pagination::current_page(),
                per_page: PER_PAGE,
            },
        )
        .await
        .or_http()?;

    Ok(to_paginator(page).appends(filters))
}
