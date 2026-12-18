# {{project}}

🇧🇷 [Versão em português](README.pt-BR.md)

A cleanstack project on Axum, created with `cleanstack new {{project}} --framework axum`
([ADR 0008](https://github.com/fernandomarca/cleanstack/blob/main/references/laravel-rust/docs/adr/0008-axum-framework.md)).
It holds the `identity` context over HTTP — users under `/api/users`, bearer tokens issued
and revoked at `/api/tokens`, `/api/version`, `/api/health`, and OpenAPI 3.1 with Swagger UI
at `/docs` while `APP_ENV=local` — on the same core a Laravel for Rust project gets:
`core/domain` and `core/application`, its SeaORM infrastructure in `core/infrastructure`
(the ambient unit of work, the transactional outbox, the idempotent inbox), migrations in
Rust in the `migration` crate, and the HTTP edge in `src/http/` with the composition root
in `src/use_cases/`. One binary runs every process, with the reference's command names:
`cargo run -- key:generate` (writes a fresh `APP_KEY` into `.env`), `migrate`, `db:seed`,
`user:token <email>`, `outbox:relay`, `outbox:retry`,
`outbox:prune`, `queue:work` (typed jobs on apalis with Redis: the outbox relay, the
welcome email through lettre or the log driver, the audit listeners) and `schedule:work`
(relay every minute, prune daily). Grow it with the generators —
`cleanstack g context <context>`, `cleanstack g scaffold <aggregate> -c <context>`,
`g aggregate`, `g resource`, `g use-case`, `g event`, `g consumer` and `cleanstack sync`
— which write the same core a Laravel for Rust project gets, with SeaORM adapters, a
migration in the `migration` crate and an `/api` unit per resource; they keep
`docs/glossary.md` and `docs/context-map.md` (and their Portuguese versions) in step.
Pages (`--inertia`) arrive in phase 3 of ADR 0008.

```shell
cp .env.example .env   # DATABASE_URL and REDIS_URL match compose.yaml
cargo run -- key:generate   # writes a fresh APP_KEY into .env
docker compose up -d   # PostgreSQL and Redis
cargo run -- migrate && cargo run -- db:seed
cargo run              # http://127.0.0.1:8000/api/health and /docs
cargo run -- queue:work      # in another terminal
cargo run -- schedule:work   # and the scheduler
cargo test --workspace
```

The seeded admin is `test@example.com` / `password`, for local development only; replace
every development credential (`compose.yaml`, seeded users) before deploying, and keep
secrets out of the repository. The `Dockerfile` builds one image whose command picks the
process: none for the web server, `queue:work`, `schedule:work`, and `migrate --force`
once per deploy.

Without `DATABASE_URL` the application still answers health and version; the routes that
need the database answer `503` with the code `database_unavailable`, and an unreachable
queue leaves outbox events for the scheduler's relay. The token lockout (five failed
attempts per email and IP lock `POST /api/tokens` for a minute) counts in this process's
memory: it resets on restart and is not shared between replicas.

The database suites run against a scratch PostgreSQL each test creates and drops through
the migrations when `TEST_DATABASE_URL` points at a database whose user may create
databases beside it, and the queue suites against a Redis when `TEST_REDIS_URL` is set;
without them they print that they are skipping and pass.
