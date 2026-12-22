# Axum reference

🇧🇷 [Versão em português](README.pt-BR.md)

The Axum reference application cleanstack generates projects from, per
[ADR 0008](../laravel-rust/docs/adr/0008-axum-framework.md). Phase 2 (API-only parity)
holds, and phase 3 — session login, CSRF, the Inertia pages with their frontend
and their generators — is in: the foundation from the phase 1 spike — configuration
from `.env`, the database connection, a
health endpoint at `/api/health`, and OpenAPI 3.1 with Swagger UI at `/docs` — now holds the
core, `core/domain` and `core/application`, identical file for file to the Laravel for Rust
reference's (a test keeps them so), with the `identity` context and the `sales` example
context, their SeaORM infrastructure in `core/infrastructure` (entities and adapters for
both contexts, the ambient unit of work propagating through a `task_local` and nesting by
savepoint, the transactional outbox with its relay, the idempotent inbox), migrations in
Rust in the `migration` crate, sequenced like the Laravel for Rust reference's, and the
HTTP edge: the same `/api` contract as the reference's — users and orders resources,
bearer tokens issued and revoked at `/api/tokens`, session login and logout at
`/login` and `/logout` (server-side sessions in Redis through tower-sessions, a
signed `HttpOnly` cookie, the same credential errors and five-failures lockout as
token issuing, and the cookie authenticating as the same actor a bearer token
does), CSRF protection on those web routes, as in Laravel's web group — the safe
`GET /login` issues the session's token in the `XSRF-TOKEN` cookie, readable by
JavaScript unlike the session cookie, and unsafe requests must echo it in the
`X-XSRF-TOKEN` or `X-CSRF-TOKEN` header or answer `419`
(`csrf_token_mismatch`) without running the handler; signing in rotates the
token, signing out clears the cookie and safe methods are exempt; on `/api` the
check is Sanctum-style, so a mutation authenticated by the session cookie must echo
the token too, while a bearer token is exempt — the same statuses, error JSON with
stable codes, `422` field errors, pagination and correlation ids — with thin handlers in
`src/http/handlers/api/<context>/<resource>/` units wired by `src/http/registry.rs`, and
the composition root in `src/use_cases/`. The pages are Inertia + React, at parity
with the reference's: `Welcome` at `/`, `Auth/Login`, the `Users` screens (list,
create, edit, delete) behind the session, and `Error` for a web `403`/`404`/`500`,
rendered by an adapter of our own (`src/http/inertia.rs`, no young crate, as the ADR
decides): a first visit answers HTML carrying the page object, an `X-Inertia` visit
the page object as JSON, a stale asset version `409` with `X-Inertia-Location`,
partial reloads honour `only`/`except`, web mutations redirect `303`, a web
validation failure redirects back with an `errors` prop while `/api` keeps its
`422`, and login/logout redirect for Inertia visits and keep answering JSON for the
rest. The shared props are the reference's (`auth.user` with id/name/email/is_admin,
the app `name`, the flashed `status`). The frontend (`resources/js`, React 19,
TypeScript, Tailwind 4, Vite, the reference's versions) builds to `public/build`,
which the Axum edge itself serves (`src/http/assets.rs`; the manifest's hash is the
Inertia asset version), `npm run dev` runs the server, the queue and Vite with HMR
beside them, and the `Dockerfile` builds the assets into the one image — no Node
process in production. No SSR and no Echo/realtime yet: both are phase 4.

One binary, several processes, with the reference's command names. With no subcommand it
serves HTTP; `cargo run -- <command>` runs the console (`src/console/`, clap): `migrate`,
`migrate:rollback`, `db:seed` (demo users and the admin `test@example.com` / `password`,
plus the example's prices), `user:token <email>`, `outbox:relay`, `outbox:retry [--id]`,
`outbox:prune [--days]`, `queue:work`, `schedule:work` and `list`. `key:generate`
writes a fresh `APP_KEY` into `.env` (creating it when missing, keeping the other
variables): the key signs the session cookie, and it is required anywhere outside
`local` and `testing` — without one there,
`/login` and `/logout` answer `503` (`app_key_unavailable`) rather than sign with a
weak key, while `local` and `testing` fall back to an ephemeral key whose sessions
do not survive a restart. Jobs are
typed and queued on apalis with Redis (`QUEUE_CONNECTION=redis`, `REDIS_URL`; `memory`
keeps them in-process for tests): recording an outbox event dispatches the relay job
after the commit, delivery queues the welcome email (lettre over SMTP, or the log driver
while `MAIL_MAILER=log`), the audit listeners and the other contexts' consumers, each
with the reference's tries and backoff, and the correlation id travels request → outbox →
job → logs. The scheduler is a small loop of our own: `outbox:relay` every minute and
`outbox:prune` daily, safe to run beside a second replica because the relay locks with
`SKIP LOCKED`. `compose.yaml` brings up PostgreSQL and Redis (and, with `--profile app`,
the production image as web, worker, scheduler and a one-shot migrate); the `Dockerfile`
builds one image whose command picks the process. The generators write this shape:
`cleanstack g scaffold` and its siblings generate the shared core with SeaORM adapters, a
migration in the `migration` crate and an `/api` unit per resource — with `--inertia`,
also a `web/` unit with the page handlers and routes, the React pages (Index, Create,
Edit) and their test, at parity with the Laravel for Rust generators; the `users` unit
above is generated that way — and `cleanstack sync` rewrites the registries (outbox
routing, `/api` routes and `API_ROUTES`, the `web/` units in `web_routes`, the migration
list, the queue's consumer jobs) from the folders. Delivery dispatches jobs instead of
broadcasts.

Two edge behaviors are worth knowing. Without `DATABASE_URL` (or with an unreachable
database at startup) the application still answers `/api/health` and `/api/version`, and
the routes that need the database answer `503` with the code `database_unavailable`; an
unreachable queue is the same shape — writes still record their outbox events and the
scheduler's relay delivers them. And the credential lockouts — five failed attempts per email
and IP lock `POST /api/tokens` and, counted separately, `POST /login` for a minute —
count in this process's memory, where the reference counts in its cache: they reset
on restart and are not shared between replicas, even though the sessions themselves
live in Redis.

```shell
cp .env.example .env   # DATABASE_URL and REDIS_URL match compose.yaml
cargo run -- key:generate   # writes a fresh APP_KEY into .env
docker compose up -d   # PostgreSQL and Redis
cargo run -- migrate
cargo run -- db:seed   # demo users, the admin test@example.com / password, and prices
npm install && npm run build   # the frontend, served from public/build
cargo run              # http://127.0.0.1:8000, /api/health and /docs (APP_ENV=local)
cargo run -- queue:work      # in another terminal: the job worker
cargo run -- schedule:work   # and the scheduler (relay every minute, prune daily)
cargo test --workspace
```

The database suites (port contracts, outbox, inbox, unit of work, console, queue,
scheduler and the HTTP feature tests) run against a scratch PostgreSQL each test creates
and drops through the migrations. Point `TEST_DATABASE_URL` at a database whose user may
create databases beside it, and `TEST_REDIS_URL` at a Redis the queue, session,
CSRF and Inertia suites may use, and they run for real; without them they print that
they are skipping and pass:

```shell
TEST_DATABASE_URL=postgres://postgres@localhost/postgres \
TEST_REDIS_URL=redis://127.0.0.1:6379 cargo test --workspace
```

`cleanstack new <name> --framework axum` writes a project from this reference, through
`cli/templates/axum/template.manifest`, the same way the Laravel for Rust reference feeds
`cleanstack new`: the foundation plus the `identity` core, its SeaORM infrastructure, its
migrations, its HTTP edge (users, tokens, version, health, docs), its console, queue,
scheduler and seeders, the container files, and the glossary and context map the
generators keep in step, without the `sales` example. A full-stack Axum project also
gets the pages' backend and the frontend (`package.json`, `resources/`, the Vite and
TypeScript config, the favicon); `--api` is strictly API-only, as a Laravel for Rust
project is: no pages, no session login or CSRF, no Inertia or assets, no
`tower-sessions`, no Node — the frontend stage of the `Dockerfile` goes with them and
`POST /login` answers `404`. The `/api` generators work in both; generating pages
(`--inertia`) works in a full-stack project and is refused in an `--api` one.
