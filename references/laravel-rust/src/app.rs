use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::{Application, inertia, model};
use serde_json::json;

use crate::http::errors::CoreError;
use crate::http::middleware::{HandleInertiaRequests, correlation_id};
use crate::routes;
use infrastructure::identity::UserModel;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_services(|services| {
            services.discover("infrastructure");
        })
        .with_errors(|errors, _| {
            // `respond` runs after every renderer, including the framework's own for `404`...
            errors.respond(|response, error, _request| {
                let Some(core) = error.downcast_ref::<CoreError>() else {
                    return response;
                };

                let response = response.into_http();
                let is_json = response
                    .headers()
                    .get("content-type")
                    .is_some_and(|value| value.as_bytes().starts_with(b"application/json"));

                if !is_json {
                    return Response::new(response);
                }

                Json(json!({ "message": core.message, "code": core.code }))
                    .into_response()
                    .with_status(error.status())
            });
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<UserModel>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(correlation_id)
                    .append(inertia::middleware(HandleInertiaRequests));
            });
            middleware.api(|api| {
                api.append(correlation_id);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
