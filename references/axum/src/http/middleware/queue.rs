//! Installs the application's queue as the ambient dispatch target for the request,
//! so a use case that records an outbox event dispatches its relay job after the
//! commit without a queue handle crossing the ports. With no queue configured the
//! request still runs: the outbox row waits and the scheduler's relay delivers it.

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use infrastructure::queue::with_queue;

use crate::AppState;

pub async fn queue(State(state): State<AppState>, request: Request, next: Next) -> Response {
    match &state.queue {
        Some(queue) => with_queue(queue.clone(), next.run(request)).await,
        None => next.run(request).await,
    }
}
