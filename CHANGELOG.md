# Changelog

🇧🇷 [Versão em português](CHANGELOG.pt-BR.md)

What changes for people who use the `cleanstack` CLI. To update, run the install command again:

```shell
cargo install cleanstack
cleanstack --version
```

To install a given version, add it, such as `--version 0.2.0`.

## Unreleased

### Added

- Axum projects gain realtime broadcasting (ADR 0008 phase 4, first slice), at
  parity with the Laravel for Rust reference's channels and event payloads but
  over the application's own WebSocket protocol — no Pusher/Reverb and no
  `REVERB_*` settings. `BROADCAST_CONNECTION=log`, the default, keeps realtime
  off: publishing only records in the log and the WebSocket upgrades answer
  `503` (`broadcast_unavailable`); `BROADCAST_CONNECTION=redis` turns it on over
  Redis pub/sub at `REDIS_URL`, and any other value is refused at startup by
  name. A full-stack project serves `/broadcasting/ws`, authenticated by the
  session cookie alone and requiring a same-origin `Origin` on the handshake
  (a cross-origin or missing one answers `403` `origin_forbidden`); every
  project, an `--api` one included (still strictly
  API-only: no pages, sessions or Node, `POST /login` answering `404`), serves
  `/api/broadcasting/ws`, authenticated by bearer token alone. There is no
  `/broadcasting/auth`: the client subscribes on the already authenticated
  socket (`{"type":"subscribe","channel":"private-users"}`), private channels
  are authorized there — `private-users` for any authenticated user — and
  events arrive as JSON `event` frames with the reference's payloads (ids only,
  no email or name), published by the outbox delivery in whichever process runs
  the relay (worker, scheduler, `outbox:relay`), at-least-once as with the jobs.
  The frontend gets its own minimal client (`resources/js/realtime.ts`, no new
  dependency, reconnecting with capped exponential backoff and resubscribing),
  and the `Users` page subscribes through it — the same notices and partial
  reload as the reference's — only while broadcasting is on, which the shared
  `broadcasting.enabled` Inertia prop reports. `cleanstack new --framework axum`
  writes the broadcast module, the handler and `tests/broadcasting.rs` into both
  modes (the test's session part full-stack only), documents
  `BROADCAST_CONNECTION` in `.env.example` and passes it in `compose.yaml`
  (`redis` beside its Redis).

- Axum projects reach full-stack parity with the Laravel for Rust reference: the page
  generators work there too — `cleanstack g scaffold --inertia` and `g resource
  --inertia` write a `web/` unit with the page handlers and routes, the React pages
  (Index, Create, Edit, from the page stubs the two frameworks now share) and their
  test, flat or with a context — and `cleanstack sync` registers `web/` units in the
  HTTP registry's `web_routes`, which the reference's own `users` pages now go through.
  At the same time `--api` becomes strict on Axum, as it already was on Laravel for
  Rust: an API-only Axum project has no pages, no session login or CSRF, no Inertia or
  assets, no `tower-sessions` and no Node, and `POST /login` answers `404`;
  `--inertia` in an API-only project is refused on both frameworks. Full-stack Axum
  projects keep the same pages, frontend and behaviour, and `describe_project` reports
  the `inertia` capability for every full-stack project.

- Axum projects gain the Inertia pages and their frontend, at parity with the Laravel
  for Rust reference: `Welcome` at `/`, `Auth/Login`, the `Users` screens behind the
  session, and `Error` for a web `403`/`404`/`500`, rendered by an Inertia adapter in
  the project itself (`src/http/inertia.rs`) — first visit as HTML carrying the page
  object, `X-Inertia` visits as JSON, `409` with `X-Inertia-Location` on a stale asset
  version, partial reloads (`only`/`except`), `303` after web mutations, web validation
  errors back as an `errors` prop while `/api` keeps its `422`, and the reference's
  shared props (`auth.user`, `name`, `status`). Login and logout redirect for Inertia
  visits and keep answering JSON for the rest. The React + TypeScript + Tailwind
  frontend (`resources/js`, Vite) builds to `public/build`, served by the Axum edge
  itself with the manifest's hash as the asset version; `npm run dev` runs the server,
  the queue and Vite with HMR, and the `Dockerfile` builds the assets into the one
  image, with no Node process in production (no SSR yet). CSRF now also
  guards `/api` Sanctum-style: a mutation authenticated by the session cookie must echo
  the token, a bearer token is exempt. `cleanstack new --framework axum` writes the
  pages and their frontend into full-stack projects; an `--api` project gets none of
  the web half (see the parity entry above).

- Axum projects gain CSRF protection on the web routes, as in Laravel's web group:
  `GET /login` issues the session's token in the `XSRF-TOKEN` cookie (readable by
  JavaScript, unlike the session cookie), and unsafe requests to `/login` and
  `/logout` must echo it in the `X-XSRF-TOKEN` or `X-CSRF-TOKEN` header or answer
  `419` (`csrf_token_mismatch`) without running the handler. Signing in rotates
  the token, signing out clears the cookie, and safe methods are exempt.

- Axum projects gain session login and logout: `POST /login` and `POST /logout`
  open and end a server-side session in Redis (tower-sessions, `REDIS_URL`) behind a
  signed `HttpOnly` cookie, with the same credential errors and five-failures-per-
  minute lockout as token issuing, and the cookie authenticates `/api` requests as
  the same actor a bearer token does. `APP_KEY` signs the cookie: outside `local`
  and `testing`, the session endpoints answer `503` (`app_key_unavailable`) until one
  is set, rather than sign with a weak key. `cargo run -- key:generate` writes a fresh
  `APP_KEY` into the project's `.env`, creating it when missing and keeping the other
  variables, and `cleanstack new --framework axum` now suggests it in the next steps.

- `cleanstack new <name> --framework axum` creates a project on Axum 0.8, per ADR 0008:
  configuration from `.env`, the database connection, the `identity` core (`core/domain` and
  `core/application`, the same files a Laravel for Rust project gets), its SeaORM
  infrastructure in `core/infrastructure` (the ambient unit of work, the transactional
  outbox, the idempotent inbox), its migrations in Rust in the `migration` crate, and its
  HTTP edge with the same `/api` contract as a Laravel for Rust project: users under
  `/api/users`, bearer tokens issued and revoked at `/api/tokens` (shown once, stored as a
  SHA-256 hash, five failed attempts per email and IP lock issuing for a minute),
  `/api/version`, `/api/health`, and OpenAPI with Swagger UI at `/docs` while
  `APP_ENV=local`. Without `DATABASE_URL` the application still answers health and version,
  and the routes that need the database answer `503` (`database_unavailable`); the token
  lockout counts in the process's memory, so it resets on restart. One binary runs every
  process with the reference's command names: `cargo run -- migrate`, `migrate:rollback`,
  `db:seed` (demo users and the admin `test@example.com` / `password`), `user:token`,
  `outbox:relay`, `outbox:retry`, `outbox:prune`, `queue:work` and `schedule:work` (relay
  every minute, prune daily). Jobs are typed and queued on apalis with Redis — recording an
  outbox event dispatches its relay after the commit, and delivery queues the welcome
  email (lettre over SMTP, or the log driver while `MAIL_MAILER=log`), the audit
  listeners and other contexts' consumers — and `compose.yaml` plus a one-image
  `Dockerfile` cover local services and deployment. The generators work on Axum projects:
  `cleanstack g scaffold`, `g aggregate`, `g resource`, `g context`, `g use-case`,
  `g event` and `g consumer` write the same core a Laravel for Rust project gets, with
  SeaORM adapters, a migration in the `migration` crate and an `/api` unit per resource,
  keeping `docs/glossary.md` and `docs/context-map.md` (and their Portuguese versions) in
  step, and `cleanstack sync` rewrites the registries from the folders — outbox routing,
  each context's consumers, the queue's consumer jobs, the migration list, and the HTTP
  registry with `API_ROUTES` and the OpenAPI merge. Generating pages (`--inertia`)
  works in full-stack Axum projects and is refused in `--api` ones, and the `/api`
  generators work in both alike (see the parity entry above). `describe_project`
  (MCP) reports the project's `framework` and `capabilities`. Without the flag, projects
  stay on Laravel for Rust, unchanged.

## 0.3.0 — 2026-12-16

New projects use laravel-rust 0.4.0. Projects created with 0.2.1 or earlier, which are on laravel-rust 0.3,
keep working with the generators of this version: the layout of the generated code is still 2, so
`cleanstack g` accepts them. Moving to 0.4.0 is up to you, and takes the steps below.

### Changed

- New projects start on [laravel-rust 0.4.0](https://github.com/laravel/rust-framework/blob/v0.4.0/docs/upgrade.md).

### Moving a project to laravel-rust 0.4.0

1. In the `Cargo.toml` at the root of the project, change the `laravel-rust` requirement from `"0.3"`
   to `"0.4"`. `cargo update` alone does not cross from 0.3 to 0.4.
2. Run `cargo update -p laravel-rust`.
3. In `#[validate]` attributes, give `one_of` an array, even for a single value: `one_of("admin", "member")`
   becomes `one_of(["admin", "member"])`, and `one_of("draft")` becomes `one_of(["draft"])`. In a project
   created by the CLI, they are in `src/http/handlers/api/identity/users/handlers.rs`.
4. In `src/http/guards.rs`, `RequestGuard::user` now takes `request: &mut Request` instead of
   `request: &Request`. The official upgrade guide does not mention this change, and without it the
   project does not compile.
5. Run `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.

People who ticked "remember me" sign in again when their session expires: the old cookies carry no
expiration date, and 0.4.0 checks it.

If your own code uses ULIDs, `load_where` on a model, `TypesenseEngine { .. }` or the other changes of the
release, follow the [official upgrade guide](https://github.com/laravel/rust-framework/blob/v0.4.0/docs/upgrade.md).

## 0.2.1 — 2026-12-15

### Fixed

- In new projects, the test that keeps contexts apart (`tests/architecture.rs`) also sees grouped imports.
  Before, it let `use domain::{identity::User, shared::RuleKind}` through in another context. In a project
  you already have, replace that file with [the current one](https://github.com/fernandomarca/cleanstack/blob/main/references/laravel-rust/tests/architecture.rs),
  keeping any check you added to it, and run `cargo test --test architecture`.

### Changed

- The README of new projects says how to install the CLI and how to register it with coding agents.

## 0.2.0 — 2026-12-15

Projects created with 0.1.0 need no change: the layout of the generated code is still 2.

### Added

- **On [crates.io](https://crates.io/crates/cleanstack)**: `cargo install cleanstack`. If you installed 0.1.0
  from GitHub, the same command replaces it.
- **`cleanstack mcp`**: coding agents, such as Claude Code, create and grow projects through MCP tools.
  `describe_project` also shows them the contexts, aggregates and events a project holds. Register it
  once per computer:

  ```shell
  claude mcp add --scope user --transport stdio cleanstack -- cleanstack mcp
  ```

  The [README](README.md#coding-agents) covers other clients, and
  [ADR 0007](references/laravel-rust/docs/adr/0007-mcp-server.md) the decision.
- **`cleanstack new .`** creates the project in the current directory, when it is empty, with that
  directory's name.

### Changed

- `cleanstack new <name>` accepts a directory that already exists, when it is empty. One that holds
  files is still refused.
- `cleanstack new` reports the directory it created instead of the two registry files.
- The CLI has about twice the dependencies, because of the MCP server, and takes longer to install.
  `cargo install` with `--no-default-features` leaves the server out.

## 0.1.0 — 2026-12-15

First release.

- `cleanstack new` creates full-stack projects (Inertia + React) or, with `--api`, API-only ones.
- `cleanstack g` generates contexts, aggregates, `/api` resources, pages, use cases, integration events
  and consumers.
- `cleanstack sync`, `cleanstack upgrade` and `cleanstack completions`.
