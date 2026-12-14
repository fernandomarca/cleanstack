use std::collections::BTreeSet;

use app::http::openapi;
use infrastructure::identity::UserModel;
use laravel::model::create;
use laravel::testing::prelude::*;

const DOCUMENTED_METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

fn api_routes(app: &Application) -> BTreeSet<(String, String)> {
    app.routes()
        .iter()
        .filter(|route| route.handler.starts_with("app::http::handlers::api::"))
        .flat_map(|route| {
            route
                .methods
                .iter()
                .map(|method| method.to_lowercase())
                .filter(|method| DOCUMENTED_METHODS.contains(&method.as_str()))
                .map(|method| (method, route.uri.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn documented_operations() -> BTreeSet<(String, String)> {
    let spec = serde_json::to_value(openapi::document()).unwrap();

    spec["paths"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(path, item)| {
            DOCUMENTED_METHODS
                .iter()
                .filter(|method| item.get(**method).is_some())
                .map(|method| ((*method).to_owned(), path.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[laravel::test]
async fn every_api_route_is_documented_and_nothing_else(app: Application) {
    let routes = api_routes(&app);
    let documented = documented_operations();

    assert!(!routes.is_empty(), "no /api routes were found");
    assert_eq!(
        routes,
        documented,
        "\nundocumented: {:?}\ndocumented but not routed: {:?}",
        routes.difference(&documented).collect::<Vec<_>>(),
        documented.difference(&routes).collect::<Vec<_>>(),
    );
}

/// Swagger UI tells operations apart by `operationId`: two operations sharing one get mixed up,
/// and "Execute" on one block calls the other.
#[test]
fn every_operation_has_a_unique_id() {
    let spec = serde_json::to_value(openapi::document()).unwrap();
    let mut seen = BTreeSet::new();

    for (path, item) in spec["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            let Some(id) = operation.get("operationId").and_then(|id| id.as_str()) else {
                panic!("{method} {path} has no operationId");
            };

            assert!(
                seen.insert(id.to_owned()),
                "operationId `{id}` is used twice ({method} {path})"
            );
        }
    }
}

#[laravel::test]
async fn the_spec_describes_bearer_authentication(app: Application) {
    let user = create!(UserModel::factory() { email: "docs@example.test" })
        .await
        .unwrap();

    app.get("/docs/openapi.json")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("components.securitySchemes.bearer.scheme", "bearer")
        .assert_json_path(
            "paths./api/users.post.responses.201.content.application/json.schema.$ref",
            "#/components/schemas/UserOutput",
        );
}

#[laravel::test]
async fn the_swagger_ui_is_served_to_signed_in_users(app: Application) {
    let user = create!(UserModel::factory() { email: "docs@example.test" })
        .await
        .unwrap();

    app.get("/docs/index.html")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("content-type", "text/html");

    app.get("/docs/swagger-initializer.js")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("/docs/openapi.json");

    app.get("/docs/nao-existe.js").acting_as(&user).await.assert_not_found();
}

#[laravel::test]
async fn guests_cannot_read_the_docs(app: Application) {
    app.get("/docs/openapi.json").await.assert_redirect_to("/login");
    app.get("/docs/index.html").await.assert_redirect_to("/login");
}
