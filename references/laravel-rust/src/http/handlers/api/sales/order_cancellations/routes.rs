use laravel::prelude::*;

use super::handlers;

/// Registered by `http::registry` inside the authenticated `/api` group.
pub fn routes(route: &mut Router) {
    route.post("/orders/{order}/cancellation", handlers::store);
}
