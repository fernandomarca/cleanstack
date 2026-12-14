use laravel::http::{Next, RequestId, middleware};
use laravel::prelude::*;

/// Puts the request id in the context, so jobs, outbox deliveries and listeners this request
/// queues log the same `correlation_id` as the request itself.
#[middleware]
pub async fn correlation_id(id: RequestId, request: Request, next: Next) -> Response {
    laravel::context::add("correlation_id", id.to_string());

    next.run(request).await
}
