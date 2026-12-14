use laravel::prelude::*;

use super::handlers;

/// Registered by `http::registry` inside the authenticated `/api` group.
pub fn routes(route: &mut Router) {
    route.get("/users", handlers::index);
    route.post("/users", handlers::store);
    route.get("/users/{user}", handlers::show);
    route.put("/users/{user}", handlers::update);
    route.delete("/users/{user}", handlers::destroy);
}
