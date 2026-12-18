use application::identity::{
    GetUserQuery, ListUsersQuery, RegisterUserCommand, RemoveUserCommand, UpdateUserCommand, UserOutput, UserSummary,
};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use validator::{Validate, ValidationError, ValidationErrors};

use crate::AppState;
use crate::http::ResourceId;
use crate::http::actor::Authenticated;
use crate::http::errors::{HttpError, OrHttp};
use crate::http::openapi::{CodedErrorResponse, ErrorResponse, PaginatedResponse, ValidationErrorResponse};
use crate::http::pagination::current_page;
use crate::http::validation::{Input, Validated, ValidatedQuery, one_of, trim};
use crate::use_cases;

const PER_PAGE: u64 = 10;

/// List users
///
/// Ten users per page, in name sequence. `search` matches names and emails, ignoring case.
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
        (status = 422, description = "Invalid search term", body = ValidationErrorResponse),
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn index(
    State(state): State<AppState>,
    authenticated: Authenticated,
    ValidatedQuery(filters): ValidatedQuery<UserFilters>,
) -> Result<Json<PaginatedResponse<UserSummary>>, HttpError> {
    let db = state.require_db()?;
    let page = use_cases::identity::list_users(db)
        .execute(
            authenticated.actor(),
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
    Ok(Json(PaginatedResponse::new(page, "/api/users", &appends)))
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
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn store(
    State(state): State<AppState>,
    authenticated: Authenticated,
    Validated(input): Validated<NewUser>,
) -> Result<(StatusCode, Json<UserOutput>), HttpError> {
    let db = state.require_db()?;
    let registered = use_cases::identity::register_user(db)
        .execute(authenticated.actor(), input.into_command())
        .await
        .or_http()?;

    Ok((StatusCode::CREATED, Json(registered)))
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
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn show(
    State(state): State<AppState>,
    authenticated: Authenticated,
    ResourceId(id): ResourceId,
) -> Result<Json<UserOutput>, HttpError> {
    let db = state.require_db()?;
    let shown = use_cases::identity::get_user(db)
        .execute(authenticated.actor(), GetUserQuery { user_id: id })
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
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    authenticated: Authenticated,
    ResourceId(id): ResourceId,
    Validated(input): Validated<ChangedUser>,
) -> Result<Json<UserOutput>, HttpError> {
    let db = state.require_db()?;
    let updated = use_cases::identity::update_user(db)
        .execute(authenticated.actor(), input.into_command(id))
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
        (status = 422, description = "Invalid `expected_version`", body = ValidationErrorResponse),
        (status = 503, description = "No database configured (`database_unavailable`)", body = CodedErrorResponse),
    )
)]
pub async fn destroy(
    State(state): State<AppState>,
    authenticated: Authenticated,
    ResourceId(id): ResourceId,
    ValidatedQuery(check): ValidatedQuery<VersionCheck>,
) -> Result<StatusCode, HttpError> {
    let db = state.require_db()?;
    use_cases::identity::remove_user(db)
        .execute(
            authenticated.actor(),
            RemoveUserCommand {
                user_id: id,
                expected_version: check.expected_version,
            },
        )
        .await
        .or_http()?;

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Validate)]
pub struct VersionCheck {
    /// The version the client last saw; omit to skip the check.
    #[validate(skip)]
    pub expected_version: Option<u64>,
}

impl Input for VersionCheck {}

#[derive(Deserialize, Serialize, Validate)]
pub struct UserFilters {
    #[validate(length(max = 100))]
    pub search: Option<String>,
    #[validate(skip)]
    pub page: Option<String>,
}

impl Input for UserFilters {
    fn prepare(&mut self) {
        trim(&mut self.search);
    }
}

/// A user to register. Only admins may register users.
#[derive(Deserialize, Validate, ToSchema)]
pub struct NewUser {
    #[validate(required, length(min = 1, max = 255))]
    #[schema(value_type = String, max_length = 255, required = true)]
    pub name: Option<String>,
    #[validate(required, email, length(max = 255))]
    #[schema(value_type = String, format = Email, max_length = 255, required = true)]
    pub email: Option<String>,
    #[validate(required, length(min = 8))]
    #[schema(value_type = String, format = Password, required = true)]
    pub password: Option<String>,
    /// Must repeat `password`; the confirmation rule above checks it.
    #[serde(default)]
    #[validate(skip)]
    #[schema(value_type = String, format = Password)]
    pub password_confirmation: Option<String>,
    /// `admin` or `member` (the default).
    #[validate(custom(function = "role_is_known"))]
    pub role: Option<String>,
}

impl Input for NewUser {
    /// The reference's `password` + `confirmed` rules: at least 8 characters (the
    /// length rule above), repeated in `password_confirmation`.
    fn check(&self, errors: &mut ValidationErrors) {
        if self.password.is_some() && self.password != self.password_confirmation {
            errors.add("password", ValidationError::new("must_match"));
        }
    }

    fn prepare(&mut self) {
        trim(&mut self.name);
        trim(&mut self.email);
        trim(&mut self.role);
        if let Some(email) = &mut self.email {
            *email = email.to_lowercase();
        }
    }
}

impl NewUser {
    pub fn into_command(self) -> RegisterUserCommand {
        RegisterUserCommand {
            name: self.name.expect("validated as required"),
            email: self.email.expect("validated as required"),
            password: self.password.expect("validated as required"),
            role: self.role,
        }
    }
}

/// A user's new values: all of them, as `PUT` replaces the user. Only admins may change users.
#[derive(Deserialize, Validate, ToSchema)]
pub struct ChangedUser {
    #[validate(required, length(min = 1, max = 255))]
    #[schema(value_type = String, max_length = 255, required = true)]
    pub name: Option<String>,
    #[validate(required, email, length(max = 255))]
    #[schema(value_type = String, format = Email, max_length = 255, required = true)]
    pub email: Option<String>,
    /// `admin` or `member`.
    #[validate(required, custom(function = "role_is_known"))]
    #[schema(value_type = String, required = true)]
    pub role: Option<String>,
    /// The version the client last saw; omit to skip the check.
    #[validate(skip)]
    pub expected_version: Option<u64>,
}

impl Input for ChangedUser {
    fn prepare(&mut self) {
        trim(&mut self.name);
        trim(&mut self.email);
        trim(&mut self.role);
        if let Some(email) = &mut self.email {
            *email = email.to_lowercase();
        }
    }
}

impl ChangedUser {
    pub fn into_command(self, user_id: Uuid) -> UpdateUserCommand {
        UpdateUserCommand {
            user_id,
            name: self.name.expect("validated as required"),
            email: self.email.expect("validated as required"),
            role: self.role.expect("validated as required"),
            expected_version: self.expected_version,
        }
    }
}

fn role_is_known(role: &str) -> Result<(), ValidationError> {
    one_of(role, &["admin", "member"])
}
