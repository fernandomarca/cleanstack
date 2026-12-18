# Axum reference

🇧🇷 [Versão em português](README.pt-BR.md)

The Axum reference application cleanstack generates projects from, per
[ADR 0008](../laravel-rust/docs/adr/0008-axum-framework.md). Phase 2 (API-only parity)
holds: the
foundation from the phase 1 spike — configuration from `.env`, the database connection, a
health endpoint at `/api/health`, and OpenAPI 3.1 with Swagger UI at `/docs` — now holds the
core, `core/domain` and `core/application`, identical file for file to the Laravel for Rust
reference's (a test keeps them so), with the `identity` context and the `sales` example
context, their SeaORM infrastructure in `core/infrastructure` (entities and adapters for
both contexts, the ambient unit of work propagating through a `task_local` and nesting by
savepoint, the transactional outbox with its relay, the idempotent inbox), migrations in
Rust in the `migration` crate, sequenced like the Laravel for Rust reference's, and the
HTTP edge: the same `/api` contract as the reference's — users and orders resources,
bearer tokens issued and revoked at `/api/tokens`, the same statuses, error JSON with
stable codes, `422` field errors, pagination and correlation ids — with thin handlers in
`src/http/handlers/api/<context>/<resource>/` units wired by `src/http/registry.rs`, and
the composition root in `src/use_cases/`.

One binary, several processes, with the reference's command names. With no subcommand it
serves HTTP; `cargo run -- <command>` runs the console (`src/console/`, clap): `migrate`,
`migrate:rollback`, `db:seed` (demo users and the admin `test@example.com` / `password`,
plus the example's prices), `user:token <email>`, `outbox:relay`, `outbox:retry [--id]`,
`outbox:prune [--days]`, `queue:work`, `schedule:work` and `list`. There is no
`key:generate` yet: nothing reads an `APP_KEY` until sessions arrive in phase 3. Jobs are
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
migration in the `migration` crate and an `/api` unit per resource, and `cleanstack sync`
rewrites the registries (outbox routing, `/api` routes and `API_ROUTES`, the migration
list, the queue's consumer jobs) from the folders. Pages (`--inertia`) are phase 3, and
delivery dispatches jobs instead of broadcasts.

Two edge behaviors are worth knowing. Without `DATABASE_URL` (or with an unreachable
database at startup) the application still answers `/api/health` and `/api/version`, and
the routes that need the database answer `503` with the code `database_unavailable`; an
unreachable queue is the same shape — writes still record their outbox events and the
scheduler's relay delivers them. And the token lockout — five failed attempts per email
and IP lock `POST /api/tokens` for a minute — counts in this process's memory, where the
reference counts in its cache: it resets on restart and is not shared between replicas,
until a shared store arrives with the sessions.

```shell
cp .env.example .env   # DATABASE_URL and REDIS_URL match compose.yaml
docker compose up -d   # PostgreSQL and Redis
cargo run -- migrate
cargo run -- db:seed   # demo users, the admin test@example.com / password, and prices
cargo run              # http://127.0.0.1:8000/api/health and /docs (APP_ENV=local)
cargo run -- queue:work      # in another terminal: the job worker
cargo run -- schedule:work   # and the scheduler (relay every minute, prune daily)
cargo test --workspace
```

The database suites (port contracts, outbox, inbox, unit of work, console, queue,
scheduler and the HTTP feature tests) run against a scratch PostgreSQL each test creates
and drops through the migrations. Point `TEST_DATABASE_URL` at a database whose user may
create databases beside it, and `TEST_REDIS_URL` at a Redis the queue suites may use, and
they run for real; without them they print that they are skipping and pass:

```shell
TEST_DATABASE_URL=postgres://postgres@localhost/postgres \
TEST_REDIS_URL=redis://127.0.0.1:6379 cargo test --workspace
```

`cleanstack new <name> --framework axum` writes a project from this reference, through
`cli/templates/axum/template.manifest`, the same way the Laravel for Rust reference feeds
`cleanstack new`: the foundation plus the `identity` core, its SeaORM infrastructure, its
migrations, its HTTP edge (users, tokens, version, health, docs), its console, queue,
scheduler and seeders, the container files, and the glossary and context map the
generators keep in step, without the `sales` example. A full-stack Axum project starts
from the same API foundation until phase 3 brings the pages; the `/api` generators work
in both.
