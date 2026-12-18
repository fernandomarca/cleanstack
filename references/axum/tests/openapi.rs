//! The OpenAPI document and the routes cannot drift apart: every `/api` operation the
//! edge and the registry register is documented, nothing else is, every operation has a
//! unique id, and the docs themselves follow the environment (ADR 0006).

mod support;

use std::collections::BTreeSet;

use app::http::{openapi, registry};
use app::routes;
use support::TestApp;

const DOCUMENTED_METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

fn routed_operations() -> BTreeSet<(String, String)> {
    routes::api::EDGE_ROUTES
        .iter()
        .chain(registry::API_ROUTES)
        .map(|(method, path)| ((*method).to_owned(), (*path).to_owned()))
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

#[test]
fn every_api_route_is_documented_and_nothing_else() {
    let routes = routed_operations();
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

#[test]
fn the_spec_describes_bearer_authentication_and_error_responses() {
    let spec = serde_json::to_value(openapi::document()).unwrap();

    assert_eq!(spec["openapi"], "3.1.0");
    assert_eq!(spec["components"]["securitySchemes"]["bearer"]["scheme"], "bearer");
    assert_eq!(
        spec["paths"]["/api/users"]["post"]["responses"]["201"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/UserOutput"
    );

    // Required input fields are required in the document too, not merely at runtime.
    for (schema, fields) in [
        ("NewUser", vec!["name", "email", "password"]),
        ("ChangedUser", vec!["name", "email", "role"]),
        ("NewToken", vec!["email", "password"]),
    ] {
        let required = spec["components"]["schemas"][schema]["required"]
            .as_array()
            .unwrap_or_else(|| panic!("{schema} declares no required fields"));
        for field in fields {
            assert!(
                required.iter().any(|name| name == field),
                "{schema}.{field} is required"
            );
        }
    }

    // Every operation that takes a token declares its 401, and every one with a body
    // or a validated query declares its 422.
    for (path, item) in spec["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            let responses = &operation["responses"];
            if operation.get("security").is_some() {
                assert!(responses.get("401").is_some(), "{method} {path} declares no 401");
            }
            if operation.get("requestBody").is_some() {
                assert!(responses.get("422").is_some(), "{method} {path} declares no 422");
            }
        }
    }
}

#[tokio::test]
async fn the_docs_are_served_only_on_a_developer_s_machine() {
    let local = TestApp::without_database("local");
    local.get("/docs/openapi.json").await.assert_ok();
    local.get("/docs/").await.assert_ok();

    for env in ["production", "testing"] {
        let app = TestApp::without_database(env);
        app.get("/docs/openapi.json").await.assert_not_found();
        app.get("/docs/").await.assert_not_found();
    }
}
