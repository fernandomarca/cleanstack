# ADR 0003 — Integrate contexts through versioned events, an inbox and an anticorruption layer

- **Status:** accepted
- **Date:** 2026-12-11
- 🇧🇷 [Versão em português](0003-integration-between-contexts.pt-BR.md)
- Builds on [ADR 0002](0002-ddd-tactical-patterns.md)

## Context

ADR 0002 stored events in an outbox but left four gaps a reference must close:

- No context reacted to another one, so integration by events was promised but never shown.
- Payloads were ad hoc `json!` values with no version: changing a field broke readers silently.
- Delivery is "at least once", yet no consumer showed how to be idempotent; a redelivered
  `identity.user_registered` sent the welcome email twice.
- A message that always failed was retried every minute forever, and nothing deleted delivered
  messages. Customers also chose the unit price of their own order lines.

## Decision

1. **Published language.** Each event other contexts may read is a type in
   `infrastructure::<context>::integration`, named with its version (`UserRemovedV1`) and
   implementing `outbox::IntegrationEvent` (`TYPE`, `VERSION`). The outbox stores `event_version`;
   readers match on `(event_type, event_version)`. Change a version only compatibly (add optional
   fields); otherwise publish `V2` beside `V1` and keep reading both until `V1` messages are gone.
2. **Anticorruption layer.** A context follows another's events in `<context>/consumers.rs`: it
   reads the payload with its own small type (`CustomerLeft`), takes only what it needs, and turns
   it into one of its own commands. It never imports the publishing context. The relay offers every
   message to the subscribers after the owning context delivers it.
3. **Consumers are queued jobs behind an inbox.** The consumer dispatches a job per message;
   the job runs its use case inside `inbox::once(consumer, message_id, ..)`, which claims
   `(consumer, message_id)` in `inbox_messages` in the same transaction as the work. A repeated
   message is skipped; a failed one rolls its claim back and retries.
4. **The system actor.** Work no person started runs as `Actor::system()` (admin rights, nil id),
   so use cases still decide authorization.
5. **First reaction: departed customers.** When identity publishes `identity.user_removed`, sales
   cancels that customer's drafts (`CancelCustomerDrafts`) and keeps placed orders.
6. **Bounded retries and housekeeping.** Each message is delivered in its own savepoint, so a
   failure also drops what it had dispatched. After `MAX_ATTEMPTS` (10) failures a message gets
   `failed_at` and waits for `outbox:retry`. `outbox:prune` (daily, keeps 7 days) deletes delivered
   messages and old inbox entries.
7. **Prices come from sales.** `AddOrderLine` asks the `PriceList` port for the SKU's price in the
   order's currency; an unlisted SKU is refused with `sales.sku_not_for_sale` (`422`).
8. **One image for every process.** The `Dockerfile` builds a single image; the command selects
   the web server, `queue:work`, `schedule:work` or `migrate --force`.

## Consequences

- Adding a reaction means one consumer arm, one job and one use case, all inside the reacting
  context; the publisher does not change.
- Events are a contract: renaming a field is a breaking change caught in review, not in production.
- Effects in the database are exactly once per consumer; effects outside it (an email) repeat only
  if the transaction commits after the email and then fails.
- Message order is not guaranteed across retries; consumers must tolerate it (ours are naturally
  order-independent).
- Set-aside messages need an operator: alert on `failed_at IS NOT NULL`.
- `POST /api/orders/{order}/lines` no longer accepts `unit_price_minor` (breaking for API clients).

## Alternatives considered

- **Consumers calling the other context's code or tables:** couples the contexts and breaks the
  architecture tests.
- **Shared event types in the shared kernel:** every context would depend on every event; the
  kernel stays limited to `DomainRule` and `RuleKind`.
- **Consuming inline in the relay:** one slow or failing consumer would block every other one.
- **A message broker (Kafka, SQS, RabbitMQ):** worth it across services; inside one deployable,
  the database outbox and the queue give the same guarantees with less to run.
