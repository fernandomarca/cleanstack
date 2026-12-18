//! The foundation answers without a database: health, the OpenAPI document and Swagger UI.

use app::{AppState, router};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

async fn get(path: &str) -> (StatusCode, String) {
    let response = router(AppState { db: None })
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn health_answers_without_a_database() {
    let (status, body) = get("/api/health").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("\"status\":\"ok\""), "{body}");
    assert!(body.contains("not configured"), "{body}");
}

#[tokio::test]
async fn the_openapi_document_lists_the_health_endpoint() {
    let (status, body) = get("/api/openapi.json").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("/api/health"), "{body}");
    assert!(body.contains("health.show"), "{body}");
}

#[tokio::test]
async fn swagger_ui_is_served_at_docs() {
    let (status, _) = get("/docs/").await;
    assert_eq!(status, StatusCode::OK);
}
