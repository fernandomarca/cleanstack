# {{project}}

🇧🇷 [Leia em português](README.pt-BR.md)

A [Laravel for Rust](https://laravel.com/rust/docs) application whose business rules live in a
Clean Architecture and DDD core (`core/`), created with `cleanstack new` from the
{{reference}} reference. It starts with the foundation and one bounded
context, `identity` (users, roles, sign-in); add your own contexts one at a time.

Read [`docs/adr/`](docs/adr) for the decisions behind the layout, [`docs/context-map.md`](docs/context-map.md)
and [`docs/glossary.md`](docs/glossary.md) for your domain, and [`AGENTS.md`](AGENTS.md) for the conventions.

## Getting started

<!-- cleanstack:web:start api=readme/requirements -->
Requirements: Rust 1.99+, Node.js 22+, Docker (or your own PostgreSQL and Redis), and optionally the
<!-- cleanstack:web:end -->
[Laravel CLI](https://laravel.com/rust/docs/installation) (otherwise use `cargo run -- <command>`).

```shell
docker compose up -d        # PostgreSQL on 5432, Redis on 6379
laravel key:generate        # creates .env from .env.example with a fresh APP_KEY
<!-- cleanstack:web:start -->
npm install
<!-- cleanstack:web:end -->
laravel migrate
laravel db:seed             # sample members, plus the admin test@example.com / password
<!-- cleanstack:web:start api=readme/run -->
laravel dev                 # web server, queue worker and Vite
<!-- cleanstack:web:end -->
```

<!-- cleanstack:web:start api=readme/open -->
Open <http://localhost:8000/login> and sign in with `test@example.com` / `password`. Run
`laravel schedule:work` in another terminal to relay outbox messages left behind.
<!-- cleanstack:web:end -->

> The seeded password and the credentials in `compose.yaml` are for local development only.

## Growing the application

The [cleanstack](https://crates.io/crates/cleanstack) CLI generates the code. Install it once per
computer:

```shell
cargo install cleanstack
```

Then, inside the project:

```shell
cleanstack g scaffold invoice -c billing number total:int 'due_on:date?'  # the whole CRUD, from the domain to /api/invoices
<!-- cleanstack:web:start -->
cleanstack g scaffold invoice -c billing number --inertia  # also its pages: list, create, edit, delete
<!-- cleanstack:web:end -->
cleanstack g scaffold invoice -c billing --dry-run  # preview without writing
cleanstack g aggregate invoice -c billing number    # only the core; then `cleanstack g resource invoice -c billing`
cleanstack g context shipping                       # a bounded context in every core crate
cleanstack g use-case approve_invoice -c billing    # a use case skeleton (`--query` for a read)
cleanstack g event invoice_paid -c billing          # a versioned integration event
cleanstack g consumer shipping --on billing.invoice_paid  # shipping reacts to it, once per message
cleanstack upgrade                                  # what changed since this project's layout (cleanstack.toml)
```

Coding agents can use the same commands as MCP tools; in Claude Code, register them with
`claude mcp add --scope user --transport stdio cleanstack -- cleanstack mcp`.

Fields are `name:type`: `string` (the default), `text`, `int`, `bool`, `date` or `uuid`, and `?`
for an optional one.

Generated names (`create_invoice`, `delete_invoice`...) are placeholders: rename them to your
context's verbs as the model gains its language, as `identity` does with `register_user` and
`remove_user`. Then run `laravel migrate`, add a contract for the new repository, and describe the
new terms and events in the rows the generators added to the glossary and the context map.
Generators never edit code you wrote; after adding, renaming or removing files by hand, run
`cleanstack sync` to rewrite the two registries the CLI owns (`core/infrastructure/src/registry.rs` and
`src/http/registry.rs`).

## Testing

```shell
cargo test -p domain -p application   # the core: milliseconds, no database
cargo test --workspace                # everything (needs PostgreSQL)
cargo clippy --workspace --all-targets -- -D warnings
<!-- cleanstack:web:start -->
npm run types:check && npm run check
<!-- cleanstack:web:end -->
```

## Before production

- Replace every development credential (`compose.yaml`, seeded users); keep secrets out of the repository.
- Serve over HTTPS and restrict CORS in `src/config/cors.rs`.
- `laravel reverb:start` is a development server: point `REVERB_*` at a WebSocket service that speaks
  the Pusher protocol, or set `BROADCAST_CONNECTION=log`.
- Alert on set-aside outbox messages (`outbox_messages.failed_at IS NOT NULL`); `laravel outbox:retry`
  sends them again.
- Build with `docker build .` and run one container per process: the web server (no command),
  `queue:work` and `schedule:work`, plus `migrate --force` once per deploy.
