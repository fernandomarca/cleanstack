# ADR 0005 — Organize the core by context once the project outgrows layers

- **Status:** proposed (deferred to the `cleanstack` repository)
- **Date:** 2026-12-13
- 🇧🇷 [Versão em português](0005-core-per-context.pt-BR.md)
- Builds on [ADR 0001](0001-clean-architecture-core.md) and [ADR 0004](0004-project-cli.md)

## Context

The core has one crate per layer (`core/domain`, `core/application`, `core/infrastructure`), each
with a module per bounded context. Cargo enforces the layers: `domain` cannot import the framework
because it does not depend on it. Contexts are kept apart only by a test (`tests/architecture.rs`):
the compiler would let `billing` import `identity`. A change to one context recompiles every
context of the crates it touches.

With two contexts this is the clearest way to teach the layers. It stops being enough when a project
has many contexts, teams that own them, or contexts that may become services of their own.

## Decision

When a project outgrows the layout by layers, organize the core with **one crate per layer in each
context**:

```
shared/kernel            DomainRule, RuleKind (today core/domain/src/shared)
shared/application       Actor, ApplicationError, ports (today core/application/src/{ports,...})
shared/infrastructure    outbox, inbox, unit of work (today core/infrastructure/src/{outbox,inbox,shared})
contexts/<context>/domain           crate <context>-domain
contexts/<context>/application      crate <context>-application
contexts/<context>/infrastructure   crate <context>-infrastructure
```

- The workspace lists `shared/*` and `contexts/*/*`, so a new context needs no edit to it.
- Both boundaries become compiler guarantees: a context reaches another only through a dependency
  someone declared, which `tests/architecture.rs` then forbids.
- The outbox registry and the framework's `discover` calls (one per infrastructure crate, which the
  framework supports) move to the application crate, the only one that knows every context.
- The CLI records the choice in `cleanstack.toml` (`structure = "contexts"`): `cleanstack new
  --structure contexts` for a new project, and `cleanstack restructure --to contexts`, a one-off
  codemod run on a clean git tree, to move an existing one; every generator keeps its syntax and
  writes to the new places.

<!-- cleanstack:skip:start -->
This repository, the academic reference, keeps the layout by layers. The decision is carried out in
the `cleanstack` repository.
<!-- cleanstack:skip:end -->

## Consequences

- Changing a context recompiles only its own crates and the application.
- The top of the tree shows the business (`billing`, `shipping`), and deleting or extracting a
  context means moving one folder.
- The project has 3 crates per context plus 3 shared ones: 18 crates with 5 contexts, each with its
  own `Cargo.toml`. The shared crates must stay small.
- The CLI's templates need a path per structure, and its end-to-end tests run once per structure.
- `restructure` rewrites imports in code people wrote, which the CLI otherwise never does; it is an
  explicit, reversible step, and `cargo check` after it tells whether something was missed.

## Alternatives considered

- **Keep the layout by layers:** right for few contexts and for teaching; the boundary between
  contexts stays a test.
- **One crate per context, with the layers as modules:** Rust cannot restrict dependencies between
  modules, so the domain could use the framework; it trades the core's most important guarantee
  for a weaker one.
