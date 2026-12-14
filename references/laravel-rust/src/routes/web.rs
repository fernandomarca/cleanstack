use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{api_docs, api_spec, sessions, users, welcome};
use crate::http::registry;

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", sessions::create);
        route.post("/login", sessions::store);
    });

    route.middleware(Authenticate).group(|route| {
        route.post("/logout", sessions::destroy);

        route.get("/users", users::index);
        route.get("/users/create", users::create);
        route.post("/users", users::store);
        route.get("/users/{user}/edit", users::edit);
        route.put("/users/{user}", users::update);
        route.delete("/users/{user}", users::destroy);

        registry::web_routes(route);

        route.get("/docs/openapi.json", api_spec::show);
        route.redirect("/docs", "/docs/index.html");
        route.get("/docs/{*path}", api_docs::show);
    });

    route.fallback(async || laravel::abort(404));
}
