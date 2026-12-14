use laravel::auth::Authenticate;
use laravel::prelude::*;

use crate::http::guards::ApiTokens;
use crate::http::handlers::api;
use crate::http::registry;

pub fn routes(route: &mut Router) {
    route.get("/version", api::version::show);

    route.post("/tokens", api::tokens::store);

    route.middleware(Authenticate::via::<ApiTokens>()).group(|route| {
        route.delete("/tokens", api::tokens::destroy);

        registry::api_routes(route);
    });
}
