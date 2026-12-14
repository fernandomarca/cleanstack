mod api_tokens;
mod outbox;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    // Each write already queues its own delivery; this catches anything left behind...
    schedule.command("outbox:relay").every_minute();
    schedule.command("outbox:prune").daily();
}
