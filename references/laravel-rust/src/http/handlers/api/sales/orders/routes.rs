use laravel::prelude::*;

use super::handlers;

/// Registered by `http::registry` inside the authenticated `/api` group.
pub fn routes(route: &mut Router) {
    route.get("/orders", handlers::index);
    route.post("/orders", handlers::store);
    route.get("/orders/{order}", handlers::show);
}
