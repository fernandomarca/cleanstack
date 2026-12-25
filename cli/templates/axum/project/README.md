# {{project}}

🇧🇷 [Versão em português](README.pt-BR.md)

A cleanstack project on Axum, created with `cleanstack new {{project}} --framework axum`
([ADR 0008](https://github.com/fernandomarca/cleanstack/blob/main/references/laravel-rust/docs/adr/0008-axum-framework.md)).
It holds the `identity` context over HTTP — users under `/api/users`, bearer tokens issued
and revoked at `/api/tokens`, `/api/version`, `/api/health`, OpenAPI 3.1 with Swagger UI
at `/docs` while `APP_ENV=local`, session login and logout at `/login` and `/logout`
(server-side sessions in Redis, CSRF on the web routes and, Sanctum-style, on
cookie-authenticated `/api` mutations; bearer tokens are exempt), and the Inertia pages
(`Welcome` at `/`, `Auth/Login`, the `Users` screens, `Error`) with their React +
TypeScript + Tailwind frontend in `resources/js`, built by Vite to `public/build` and
served by the Axum edge itself — on the same core a Laravel for Rust project gets:
`core/domain` and `core/application`, its SeaORM infrastructure in `core/infrastructure`
(the ambient unit of work, the transactional outbox, the idempotent inbox), migrations in
Rust in the `migration` crate, and the HTTP edge in `src/http/` with the composition root
in `src/use_cases/`. One binary runs every process, with the reference's command names:
`cargo run -- key:generate` (full-stack only: writes a fresh `APP_KEY` into `.env`),
`migrate`, `db:seed`, `user:token <email>`, `outbox:relay`, `outbox:retry`, `outbox:prune`,
`queue:work` (typed jobs on apalis with Redis: the outbox relay, the
welcome email through lettre or the log driver, the audit listeners) and `schedule:work`
(relay every minute, prune daily). Grow it with the generators —
`cleanstack g context <context>`, `cleanstack g scaffold <aggregate> -c <context>`,
`g aggregate`, `g resource`, `g use-case`, `g event`, `g consumer` and `cleanstack sync`
— which write the same core a Laravel for Rust project gets, with SeaORM adapters, a
migration in the `migration` crate and an `/api` unit per resource; they keep
`docs/glossary.md` and `docs/context-map.md` (and their Portuguese versions) in step.
Generating pages works too: `cleanstack g scaffold <aggregate> -c <context> --inertia`
(and `g resource --inertia`) also writes a `web/` unit with the page handlers and
routes, the React pages (Index, Create, Edit) and their test, and `cleanstack sync`
registers the unit in `web_routes`. A project created with `--api` is strictly
API-only instead: none of the web half above — no pages, session login, CSRF or
Inertia, no `package.json`, `resources/` or Node toolchain, `POST /login` answering
`404`, its `Dockerfile` building without the frontend stage — and `--inertia` is
refused there.

Realtime broadcasting is the application's own WebSocket protocol — no
Pusher/Reverb and no separate realtime server. `BROADCAST_CONNECTION=log`, the
default in `.env.example`, keeps it off (publishing only logs, the WebSocket
upgrades answer `503` `broadcast_unavailable`); `BROADCAST_CONNECTION=redis`
turns it on over Redis pub/sub at `REDIS_URL`, and `compose.yaml` passes that
to the app beside its Redis. Every project serves `/api/broadcasting/ws`,
authenticated by bearer token alone, where the client subscribes on the
authenticated socket itself — `{"type":"subscribe","channel":"private-users"}`
— and receives the identity events (`UserCreated`, `UserUpdated`,
`UserRemoved`, ids only) the outbox delivery publishes, in whichever process
runs the relay. A full-stack project also serves `/broadcasting/ws`,
authenticated by the session cookie alone and requiring a same-origin
`Origin` on the handshake (a cross-origin or missing one answers `403`
`origin_forbidden`, so another site cannot ride the session cookie), and
its frontend client
(`resources/js/realtime.ts`, no new dependency) subscribes the `Users` page
through it while broadcasting is on.

```shell
cp .env.example .env   # DATABASE_URL and REDIS_URL match compose.yaml
cargo run -- key:generate   # full-stack only: writes a fresh APP_KEY into .env
docker compose up -d   # PostgreSQL and Redis
cargo run -- migrate && cargo run -- db:seed
npm install && npm run build   # full-stack only: the frontend, served from public/build
cargo run              # http://127.0.0.1:8000, /api/health and /docs (npm run dev for Vite HMR)
cargo run -- queue:work      # in another terminal
cargo run -- schedule:work   # and the scheduler
cargo test --workspace
```

The seeded admin is `test@example.com` / `password`, for local development only; replace
every development credential (`compose.yaml`, seeded users) before deploying, and keep
secrets out of the repository. The `Dockerfile` builds one image — the frontend assets
included, no Node process in production — whose command picks the process: none for the
web server, `queue:work`, `schedule:work`, and `migrate --force` once per deploy.

Without `DATABASE_URL` the application still answers health and version; the routes that
need the database answer `503` with the code `database_unavailable`, and an unreachable
queue leaves outbox events for the scheduler's relay. The token lockout (five failed
attempts per email and IP lock `POST /api/tokens` for a minute) counts in this process's
memory: it resets on restart and is not shared between replicas.

The database suites run against a scratch PostgreSQL each test creates and drops through
the migrations when `TEST_DATABASE_URL` points at a database whose user may create
databases beside it, and the queue, session, CSRF, Inertia and broadcasting suites against a Redis
when `TEST_REDIS_URL` is set; without them they print that they are skipping and pass.
`npm run types:check` and `npm run check` cover the frontend (full-stack projects).
