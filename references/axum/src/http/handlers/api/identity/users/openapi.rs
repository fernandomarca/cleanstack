use application::identity::{UserOutput, UserSummary};

use super::handlers;

/// Merged by `http::registry` into `openapi::document()`.
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(handlers::index, handlers::store, handlers::show, handlers::update, handlers::destroy),
    components(schemas(UserOutput, UserSummary)),
    tags((name = "users", description = "Registering, listing, showing, updating and removing users (identity context)"))
)]
pub struct Api;
