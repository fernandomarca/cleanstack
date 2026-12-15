# ADR 0005 — Organize the core by context once the project outgrows layers

- **Status:** proposed, on hold until a project needs it (see "When to take it up")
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

### The layouts compared

With two contexts, `billing` and `shipping`. 📦 is a crate and 📁 a module inside one:

**Layers (today): one crate per layer**

```
shop/                          📦 the application
└── core/
    ├── domain/                📦  ← without the framework
    │   ├── billing/           📁
    │   ├── shipping/          📁
    │   └── shared/            📁
    ├── application/           📦  ← without the framework
    │   ├── billing/           📁
    │   └── shipping/          📁
    └── infrastructure/        📦  ← uses the framework
        ├── billing/           📁
        ├── shipping/          📁
        └── outbox, inbox...   📁
```

**A: one crate per context**

```
shop/                          📦 the application
├── contexts/
│   ├── billing/               📦  ← all of it sees the framework
│   │   ├── domain/            📁
│   │   ├── application/       📁
│   │   └── infrastructure/    📁
│   └── shipping/              📦
│       └── (the same 3)       📁📁📁
└── shared/                    📦📦📦
```

**B: two crates per context**

```
shop/                          📦 the application
├── contexts/
│   ├── billing/
│   │   ├── core/              📦  ← without the framework
│   │   │   ├── domain/        📁
│   │   │   └── application/   📁
│   │   └── infrastructure/    📦  ← uses the framework
│   └── shipping/
│       └── (the same 2)       📦📦
└── shared/                    📦📦📦
```

**C: one crate per layer and context**

```
shop/                          📦 the application
├── contexts/
│   ├── billing/
│   │   ├── domain/            📦  ← without the framework
│   │   ├── application/       📦  ← without the framework
│   │   └── infrastructure/    📦  ← uses the framework
│   └── shipping/
│       └── (the same 3)       📦📦📦
└── shared/                    📦📦📦
```

The compiler guards a boundary between crates; a boundary between modules needs a test:

| Boundary | Layers | A | B | C |
|---|---|---|---|---|
| The domain does not use the framework | compiler | test | compiler | compiler |
| The domain does not use the application | compiler | test | test | compiler |
| A context does not use another | test | compiler | compiler | compiler |
| Crates with 7 contexts | 4 | 11 | 18 | 25 |

A prototype (2026-12-15) split generated API projects into each layout; every test carried over
passed except the one in `tests/architecture.rs` that looks for the contexts in their old place. We
tried B's three boundaries, where the compiler refused the framework and the other context, and the
domain of A, which could use the framework; the rest of the table follows from the dependencies.
Median of five rebuilds, in seconds, after changing one context's domain, on a 16-thread machine:

| | Layers | A | B | C |
|---|---|---|---|---|
| `cargo check`, 7 contexts | 2.7 | 1.5 | 1.5 | 1.6 |
| Application build, 7 contexts | 4.7 | 3.3 | 3.3 | 3.5 |
| Core tests build, 7 contexts | 1.3 | 1.4 | 0.6 | 0.7 |
| `cargo check`, 21 contexts | 6.3 | 2.8 | 2.8 | 2.9 |
| Application build, 21 contexts | 10.3 | 5.9 | 6.0 | 6.3 |
| Core tests build, 21 contexts | 3.3 | 1.5 | 0.6 | 0.6 |

The split layouts build the tests of the changed context only. The 7 contexts hold 16 thousand lines
of core, the 21 hold 46 thousand. The gain grows with the project, and with a few contexts it is about
a second. It has a floor: the application crate depends on every context, so it always rebuilds.

## Decision

When a project outgrows the layout by layers, organize the core with **one crate per layer in each
context** (C), or with two crates per context (B), which the measurements favour: it builds as fast
with a third fewer crates per context, and leaves one boundary to a test. Choose between them when
this is taken up; what follows describes C, and B only joins its first two crates:

```
shared/kernel            DomainRule, RuleKind (today core/domain/src/shared)
shared/application       Actor, ApplicationError, ports (today core/application/src/{ports,...})
shared/infrastructure    outbox, inbox, unit of work (today core/infrastructure/src/{outbox,inbox,shared})
contexts/<context>/domain           crate <context>-domain
contexts/<context>/application      crate <context>-application
contexts/<context>/infrastructure   crate <context>-infrastructure
```

- The workspace lists `shared/*` and `contexts/*/*`, but a new context still edits the root
  `Cargo.toml`: the application depends on its crates, and `[workspace.dependencies]` names them.
- Both boundaries become compiler guarantees: a context reaches another only through a dependency
  someone declared, which `tests/architecture.rs` then forbids.
- The outbox registry and the framework's `discover` calls (one per infrastructure crate, which the
  framework supports) move to the application crate, the only one that knows every context. The
  outbox, which calls the contexts today, receives its routes from the application instead.
- The CLI records the choice in `cleanstack.toml` (`structure = "contexts"`): `cleanstack new
  --structure contexts` for a new project, and `cleanstack restructure --to contexts`, a one-off
  codemod run on a clean git tree, to move an existing one; every generator keeps its syntax and
  writes to the new places.

<!-- cleanstack:skip:start -->
This repository, the academic reference, keeps the layout by layers. The decision is carried out in
the `cleanstack` repository.
<!-- cleanstack:skip:end -->

### When to take it up

When a real project has one of these: more than about ten contexts, teams that own contexts, or a
context about to become a service. Until then the layout by layers stays, and `tests/architecture.rs`
keeps the contexts apart; since 0.2.1 it also sees grouped imports.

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
- **One crate per context, with the layers as modules (A):** the fewest crates of the three and the
  same gain in the application build. But the crate depends on the framework for its infrastructure,
  so the domain can use it too: in the prototype, a domain that opened a database transaction
  compiled. It trades the compiler's guarantee between layers for one between contexts, and testing a
  context's domain compiles its adapters too.
