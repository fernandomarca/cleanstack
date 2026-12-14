# ADR 0001 — A layered core (Clean Architecture) with Laravel for Rust as a detail

- **Status:** accepted for modules with real business rules
- **Date:** 2026-12-10
- 🇧🇷 [Versão em português](0001-clean-architecture-core.pt-BR.md)
- Extended by [ADR 0002](0002-ddd-tactical-patterns.md)

## Context

Laravel for Rust (Inertia, queues, broadcasting) puts business rules in handlers and models
(`#[model]`) by default, which couples the rules to the database and to HTTP. For domains with
real business rules (pricing, billing, scheduling, compliance), we want rules that are tested
without a database and that do not depend on the framework.

## Decision

A Cargo workspace with three crates under `core/`, plus the application crate (`src/`):

| Crate | Responsibility | May depend on |
| --- | --- | --- |
| `core/domain` | Entities, value objects, domain events and rules | pure libraries only (`thiserror`, `uuid`, `jiff`) |
| `core/application` | Use cases, ports (traits), `Page<T>`, `Actor` | `domain`, `serde`, `utoipa`, `thiserror`, `tracing`, `uuid`, `jiff` |
| `core/infrastructure` | Port adapters built on Laravel; `<Name>Model`; framework events, jobs and listeners | `application`, `domain`, `laravel-rust` |
| `src/` (`app`) | Routes, handlers, Inertia, composition (`use_cases/`, one module per context), error translation (`http/errors.rs`), OpenAPI (`http/openapi.rs`) | everything |

Conventions:

- Every use case takes a `<Action>Command` (or `<Action>Query`) and returns an `<Action>Output`;
  HTTP responses serialize the `Output`, never a framework model.
- Reads go through query ports (`UserQueries`) that return summaries (`UserSummary`) without
  loading entities.
- Writes run inside the `UnitOfWork` port (implemented with `db::transaction`); the framework only
  delivers jobs, broadcasts and listeners after the commit.
- Port fakes and contract checks live in `application::testing` (`testing` feature); the same
  checks run against the fake and against the real adapter.
- `tests/architecture.rs` fails if `domain` or `application` mention the framework;
  `tests/infrastructure_discovery.rs` fails if `src/app.rs` stops calling
  `services.discover("infrastructure")`; `tests/openapi.rs` fails if the `/api` routes and the
  OpenAPI document diverge.

## Consequences

Positive:

- Domain rules and use cases are tested in milliseconds, without a database.
- Swapping the database, queue or WebSocket transport only touches `infrastructure`.
- The API contract is explicit (`Output`): new table columns never leak to clients.

Negative (measured on the `users` module):

- About 12× more production code than the direct framework version (358 versus 30 lines for
  registering and removing users), plus mapping between `UserModel`, `User`, `Command` and
  `Output`.
- One or two extra queries per write (reloading entities and models).
- Route model binding and `fills = Model` on inputs are no longer available.
- Compiler limitations with generic `async` and `Send`: the `UnitOfWork` port uses boxed futures
  (`BoxFuture`) so handlers stay `Send` (rust-lang/rust#100013).
- Changing an `Output` changes the API contract; versioned APIs will need their own response DTOs
  in the HTTP layer.

## When to use it

Use the core for modules with meaningful business rules. Simple CRUD and admin screens may use the
framework directly, without speculative ports or repositories.
