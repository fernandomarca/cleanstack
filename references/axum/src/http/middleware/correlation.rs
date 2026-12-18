//! The correlation id: taken from the request's `x-request-id` header when it carries a
//! usable one, generated otherwise, put in the infrastructure's task-local context so
//! outbox messages recorded while handling the request carry it, and echoed back on the
//! response — the reference's middleware of the same name, plus the header its framework
//! sets around it.

use axum::extract::Request;
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;
use infrastructure::shared::with_correlation_id;
use uuid::Uuid;

pub const HEADER: &str = "x-request-id";

pub async fn correlation_id(request: Request, next: Next) -> Response {
    let id = request
        .headers()
        .get(HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| usable(value))
        .map(str::to_owned)
        .unwrap_or_else(|| Uuid::now_v7().to_string());

    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let started = std::time::Instant::now();
    let mut response = with_correlation_id(id.clone(), async move { next.run(request).await }).await;

    tracing::info!(
        correlation_id = %id,
        %method,
        %path,
        status = response.status().as_u16(),
        duration_ms = started.elapsed().as_millis() as u64,
        "request"
    );
    if let Ok(value) = HeaderValue::from_str(&id) {
        response.headers_mut().insert(HEADER, value);
    }
    response
}

/// A header value worth trusting as an id: present, bounded, and printable, so it can
/// be stored on outbox messages and echoed without surprises.
fn usable(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128 && value.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
}
