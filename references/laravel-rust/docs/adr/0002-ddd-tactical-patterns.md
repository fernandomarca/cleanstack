# ADR 0002 — DDD tactical patterns: contexts, identity, concurrency, outbox, actors and error codes

- **Status:** accepted
- **Date:** 2026-12-10
- 🇧🇷 [Versão em português](0002-ddd-tactical-patterns.pt-BR.md)
- Builds on [ADR 0001](0001-clean-architecture-core.md)

## Context

ADR 0001 separated the core from the framework, but its only example (users) had trivial rules
and left gaps: identities assigned by the database, no updates, events delivered only in memory,
authorization absent from the use cases, and errors without stable codes.

## Decision

1. **Bounded contexts.** Each crate holds one module per context (`identity`, `sales`), plus
   `domain::shared` as a minimal shared kernel. Contexts never import each other; sales refers to
   customers by id only. See the [context map](../context-map.md).
2. **Identity chosen before storage.** Aggregates receive a UUIDv7 from the `IdGenerator` port,
   so an aggregate is complete from birth. Users switched from integer ids to UUIDv7.
3. **A real aggregate.** `Order` owns its `OrderLine`s and keeps its invariants (single currency,
   1–20 lines, merged SKUs, `Draft → Placed | Cancelled`). Amounts are `Money` in minor units.
4. **Optimistic concurrency.** Aggregates carry a `version`; repositories save with
   `WHERE version = ?` and fail with `ApplicationError::Conflict` (`409`). Clients may also send
   `expected_version` to refuse a change based on what they last saw.
5. **Transactional outbox.** Event publishers store events in `outbox_messages` inside the use
   case's transaction; `RelayOutbox` (queued, dispatched on commit) delivers them with
   `SKIP LOCKED`, and `outbox:relay` runs every minute to catch up. Messages carry the request's
   correlation id.
6. **Authorization in use cases.** Every use case receives an `Actor`; permissions are decided in
   the application layer, the same way for web, API, console and jobs. Someone else's aggregate is
   reported as not found.
7. **Stable error codes.** Domain errors implement `DomainRule` (`code`, `kind`); the HTTP edge
   maps the kind to `422` (with the field), `403` or `409`, and JSON bodies carry `code`.
8. **Ports for time and ids.** `Clock` and `IdGenerator` keep use cases deterministic in tests.
9. **Stronger guard tests.** Architecture tests read `cargo metadata` (transitive dependencies)
   and check context isolation; property tests (`proptest`) cover value objects.
10. **Scaffolding.** `laravel make:module <aggregate> --context <context>` generates the four
    layers, so new modules follow these decisions by default.

## Consequences

- More code per module than ADR 0001 measured, in exchange for rules that hold under concurrency
  and events that are never lost nor sent for rolled-back changes.
- Delivery is at least once: a consumer may see an outbox message twice after a crash between
  delivery and marking it published, so consumers must be idempotent.
- `expected_version` is optional; clients that skip it still get protection from concurrent saves.
- The outbox table grows; prune published rows periodically.

## Alternatives considered

- **Database sequences for ids:** simpler, but aggregates would be incomplete until stored.
- **Pessimistic locking:** blocks readers and needs held locks across requests.
- **Dispatching events directly after commit:** loses events when the process stops in between.
