# ADR 0006 — Offer API-only projects with `cleanstack new --api`

- **Status:** accepted
- **Date:** 2026-12-14
- 🇧🇷 [Versão em português](0006-api-only-projects.pt-BR.md)
- Builds on [ADR 0001](0001-clean-architecture-core.md) and [ADR 0004](0004-project-cli.md)

## Context

Every project `cleanstack new` creates is full stack: Inertia + React pages, session login, Vite,
and the `/api` routes beside them. A project that only serves an API (a mobile app's backend,
another service's) carries a frontend it never runs: about 1,800 lines of its own code (pages,
web handlers, session login, their tests), `package.json` with its lock and about 360 MB of
`node_modules`, a Node stage in the `Dockerfile`, a frontend job in CI, and the framework's
default `inertia` and `minijinja` features.

The core does not change: `core/domain` and `core/application` never see the web, and the `/api`
routes already authenticate with the `ApiTokens` bearer guard, issued by `POST /api/tokens` or
`user:token`. Three things are tied to the session today:

- **`/docs`** (Swagger UI and `openapi.json`) sits in the web group, behind login.
- **Private channel authorization**, `POST /broadcasting/auth`, which `routing.channels` always
  puts in the web group, where it reads the session user.
- **The identity edge:** the `/api/users` handlers import their inputs (`NewUser`, `ChangedUser`,
  `UserFilters`) and the list query from the web handler `src/http/handlers/users.rs`. The
  generators already do the reverse: a generated page imports its inputs from its `/api` unit.

A prototype (the reference with the web removed, on `laravel-rust` 0.3) checked the way out:

- The framework lets a `Channels` be routed as an ordinary `POST` handler, so channel
  authorization works in the `api` group behind `Authenticate::via::<ApiTokens>()`.
- `routing.routes(...)` registers routes outside both groups, and the routing closure gets the
  configuration, so `/docs` can be registered only when `APP_ENV=local`.
- With `default-features = false`, the project compiles without `inertia` and `minijinja`;
  clippy is clean and 103 tests pass (the reference has 130; the rest test pages, login and
  `/docs`).
- The Rust side barely shrinks (469 to 463 crates in the dependency tree, 208 to 186 files): the
  gain is the whole Node toolchain, not compile time.

## Decision

`cleanstack new <name> --api` creates an API-only project; without the flag, projects stay full
stack.

- **Recorded choice:** `cleanstack.toml` gets `stack = "api"`; a missing `stack` means `"full"`,
  so existing projects need no change.
- **What it leaves out:** the frontend (`resources/`, `vite.config.ts`, `package.json` and its
  lock, `tsconfig.json`, the `inertia-frontend` skill), the web edge (`routes/web.rs`, the
  `sessions`, `users` and `welcome` handlers, `HandleInertiaRequests`) and their tests. The
  manifest lists them in a `[web]` section. In shared files, code between
  `cleanstack:web:start` and `cleanstack:web:end` stays out too (the session guard, the web group,
  the `Dockerfile` assets stage, the CI frontend job, the `VITE_*` variables). Where the API
  stack needs different code instead, the start marker names a stub in
  `cli/templates/laravel-rust/api/` that takes the block's place.
- **The framework** is declared with `default-features = false` and the features the project uses.
- **`/docs`** is served only when `APP_ENV=local`, outside both groups; production serves no
  documentation, and `tests/openapi.rs` keeps the document in step with the routes.
- **Broadcasting:** channels are also authorized at `POST /api/broadcasting/auth` behind
  `ApiTokens`, in both stacks, so mobile clients can subscribe. The full stack keeps
  `/broadcasting/auth` with the session for the browser.
- **The identity edge is reversed in the reference, for both stacks:** the inputs and the list
  query move to `src/http/handlers/api/identity/users/handlers.rs`, and the web handler imports
  them, as generated pages do.
- **Generators:** in an API project, `--inertia` is refused with a message that says why, `sync`
  writes no `web_routes`, and no page formatting runs. `cleanstack new --api` lists next steps
  without `npm`.
- **Tests:** the end-to-end tests create, scaffold and compile a project once per stack.

Moving a project from one stack to the other is out of scope: it is a manual change.

## Consequences

- An API project has no Node toolchain: no `npm install`, a one-stage `Dockerfile`, two CI jobs
  instead of three.
- The core is the same in both stacks, which is the point of ADR 0001: the choice lives entirely
  at the edge.
- Full-stack projects gain token-authorized channels for non-browser clients.
- The CLI has a second path through the template: the `[web]` section, the web markers and the
  replacement stubs must stay in step with the reference. The end-to-end tests per stack catch a
  break; their run time doubles.
- With ADR 0005, the matrix becomes structure × stack (four combinations); that ADR should plan
  its tests with both stacks in mind.
- Moving the identity inputs changes the foundation of new projects but not generated code, so
  `layout` is not bumped.

## Alternatives considered

- **A guide to remove the web by hand:** cheap, but it falls behind the reference, and the CLI
  would keep offering `--inertia` to projects that cannot use it.
- **A second reference, `references/laravel-rust-api`:** everything outside the web would be
  duplicated and drift apart.
- **`/docs` public, or behind basic auth, in production:** public exposes the whole API surface;
  basic auth adds a second credential to manage. Local only is the smallest surface.
- **API projects without broadcasting:** simpler, but the framework already supports token
  authorization for channels, and a mobile client is the usual reason for an API-only project.
