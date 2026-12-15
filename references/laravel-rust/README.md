# laravel-rust-clean

A [Laravel for Rust](https://laravel.com/rust/docs) boilerplate with a **Clean Architecture and DDD
core**: business rules live in framework-free crates organized by bounded context, and Laravel is
an implementation detail.

🇧🇷 [Leia em português](README.pt-BR.md)

> This is a community project. It is not affiliated with or endorsed by Laravel.

## Why

Laravel for Rust is productive: routing, Inertia, ORM, queues and broadcasting out of the box.
Its default style, though, puts business rules in handlers and models, so they can only be tested
with a database and they move with every framework change.

This boilerplate keeps everything Laravel offers at the edges and moves the rules into a core that
the compiler, and the test suite, keep independent from the framework:

```mermaid
flowchart LR
    app["src/ (app)<br/>routes · handlers · Inertia · OpenAPI"] --> infra["core/infrastructure<br/>adapters · outbox"]
    app --> application
    infra --> application["core/application<br/>use cases · ports · Actor"]
    application --> domain["core/domain<br/>aggregates · value objects · rules"]
```

| Crate | Holds | Depends on the framework? |
| --- | --- | --- |
| `core/domain` | Aggregates, value objects, domain events and rules, one module per bounded context | **No**, not even transitively (tested) |
| `core/application` | Use cases (`Command` → `Output`), ports, `Actor`, in-memory fakes and port contracts | **No**, not even transitively (tested) |
| `core/infrastructure` | Adapters implementing the ports: models, repositories, queries, unit of work, clock, id generator, transactional outbox | Yes |
| `src/` (`app`) | Routes, thin handlers, Inertia pages, composition root, HTTP error translation, OpenAPI | Yes |

Read more: [ADR 0001](docs/adr/0001-clean-architecture-core.md) (layers and their cost),
[ADR 0002](docs/adr/0002-ddd-tactical-patterns.md) (DDD patterns),
[ADR 0003](docs/adr/0003-integration-between-contexts.md) (integration between contexts),
[ADR 0005](docs/adr/0005-core-per-context.md) (when to organize the core by context instead),
[ADR 0006](docs/adr/0006-api-only-projects.md) (API-only projects),
[ADR 0007](docs/adr/0007-mcp-server.md) (the CLI for coding agents, over MCP),
[context map](docs/context-map.md) and [glossary](docs/glossary.md).

## Architecture

The system design (in Portuguese) covers the runtime processes, the crates and their dependency rule,
the write path through the transactional outbox, and a reference AWS deployment (a suggestion, not
part of this repository):

<a href="docs/system-design.svg">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/system-design-dark.svg">
    <img alt="System design" src="docs/system-design.svg">
  </picture>
</a>

The source is [`docs/system-design.excalidraw`](docs/system-design.excalidraw): open it at
[excalidraw.com](https://excalidraw.com) or with the VS Code extension. After editing it, export it
again as SVG to `docs/system-design.svg` (light) and `docs/system-design-dark.svg` (dark).

## What's included

Two bounded contexts show each pattern and each framework feature inside the architecture:

| | Where |
| --- | --- |
| **`sales` context**: the `Order` aggregate with `OrderLine`s, `Money` in minor units, `Draft → Placed \| Cancelled` | [`core/domain/src/sales/`](core/domain/src/sales) |
| **`identity` context**: `User` with roles and the whole CRUD in its own words (register, show, list, update, remove); only admins change users, nobody removes or demotes themselves | [`core/domain/src/identity/`](core/domain/src/identity) |
| Identities chosen before storage (UUIDv7 via the `IdGenerator` port) | [`core/application/src/ports.rs`](core/application/src/ports.rs) |
| Optimistic concurrency: `version` on aggregates, `expected_version` in commands, `409` on stale writes | [`core/application/src/sales/`](core/application/src/sales) |
| Authorization in use cases through an `Actor` | [`core/application/src/actor.rs`](core/application/src/actor.rs) |
| Stable error codes (`sales.order_not_draft`, `conflict.stale_version`, …) in every JSON error | [`core/domain/src/shared/mod.rs`](core/domain/src/shared/mod.rs), [`src/http/errors.rs`](src/http/errors.rs) |
| Transactional outbox: versioned integration events stored with the change, delivered after commit (one savepoint each), set aside after 10 failures (`outbox:retry`), pruned daily (`outbox:prune`) | [`core/infrastructure/src/outbox/`](core/infrastructure/src/outbox), [`docs/context-map.md`](docs/context-map.md#published-events) |
| Integration between contexts: when identity removes a user, sales cancels their drafts, through an anticorruption layer and an idempotent consumer (inbox) | [`core/infrastructure/src/sales/consumers.rs`](core/infrastructure/src/sales/consumers.rs), [`core/infrastructure/src/inbox/`](core/infrastructure/src/inbox) |
| Prices from the sales price list (`PriceList` port), never from the client | [`core/application/src/sales/ports.rs`](core/application/src/sales/ports.rs) |
| Correlation id from the request into jobs and outbox messages | [`src/http/middleware/correlation.rs`](src/http/middleware/correlation.rs) |
| Queued welcome email, audit listeners, WebSocket broadcasts on private channels (Reverb) | [`core/infrastructure/src/identity/`](core/infrastructure/src/identity), [`core/infrastructure/src/sales/`](core/infrastructure/src/sales) |
| Inertia + React pages (login, users list with search, registration), session login, API tokens | [`resources/js/pages/`](resources/js/pages), [`src/http/handlers/`](src/http/handlers) |
| OpenAPI 3.1 with `utoipa` + Swagger UI at `/docs`, one part per bounded context | [`src/http/openapi.rs`](src/http/openapi.rs), [`src/http/handlers/api/`](src/http/handlers/api) |
| The `cleanstack` CLI generating contexts and aggregates across every layer | [`cli/`](../../cli) |
| One container image for the web server, queue worker, scheduler and migrations | [`Dockerfile`](Dockerfile), [`compose.yaml`](compose.yaml) |

## Requirements

- Rust 1.99 or later
- Node.js 24 and npm
- Docker (for the PostgreSQL and Redis in [`compose.yaml`](compose.yaml)), or your own PostgreSQL and Redis
- Optional: the [Laravel CLI](https://laravel.com/rust/docs/installation). Without it, replace
  `laravel <command>` with `cargo run -- <command>`.

## Getting started

```shell
git clone <your-fork-url> my-app && cd my-app

docker compose up -d        # PostgreSQL on 5432, Redis on 6379
laravel key:generate        # creates .env from .env.example with a fresh APP_KEY
npm install
laravel migrate
laravel db:seed             # sample members, the admin test@example.com / password, and prices
laravel dev                 # web server, queue worker and Vite
```

Open <http://localhost:8000/login> and sign in with `test@example.com` / `password`.

> The seeded password and the credentials in `compose.yaml` are for local development only.

The scheduler delivers outbox messages left behind (for example after a crash); run
`laravel schedule:work` in another terminal to enable it locally.

### Realtime updates (optional)

The users list refreshes live, and customers receive their orders' changes, through Laravel Reverb:

1. In `.env`, set `BROADCAST_CONNECTION=reverb` and fill `REVERB_APP_ID`, `REVERB_APP_KEY` and
   `REVERB_APP_SECRET` with values of your own (for example `openssl rand -hex 16` for the key and
   `openssl rand -hex 32` for the secret).
2. Run `laravel reverb:start` in a second terminal, and restart `laravel dev` so Vite picks up the key.

Clients outside the browser authorize their private channels at `POST /api/broadcasting/auth`, with
their API token.

### The API

```shell
# Issue a token (shown once; only its hash is stored)
TOKEN=$(curl -s -X POST http://localhost:8000/api/tokens -H "Accept: application/json" \
  -H "Content-Type: application/json" -d '{"email":"test@example.com","password":"password"}' | jq -r .token)
AUTH=(-H "Accept: application/json" -H "Content-Type: application/json" -H "Authorization: Bearer $TOKEN")

ORDER=$(curl -s -X POST http://localhost:8000/api/orders "${AUTH[@]}" -d '{"currency":"BRL"}' | jq -r .id)
curl -s -X POST http://localhost:8000/api/orders/$ORDER/lines "${AUTH[@]}" \
  -d '{"sku":"COFFEE-250G","quantity":2,"expected_version":1}'
curl -s -X POST http://localhost:8000/api/orders/$ORDER/placement "${AUTH[@]}" -d '{"expected_version":2}'
```

Errors that are not about one field come back as `{"message": "...", "code": "..."}`, for example
`409 {"code": "conflict.stale_version"}`. While signed in, browse the whole API at
<http://localhost:8000/docs>.

## Testing

```shell
cargo test -p domain -p application   # the core: milliseconds, no database
cargo test --workspace                # everything (needs PostgreSQL)
(cd ../../cli && cargo test -- --ignored)        # generates into a copy of the project and compiles it
cargo clippy --workspace --all-targets -- -D warnings
npm run types:check && npm run check
```

Guard tests worth knowing:

- [`tests/architecture.rs`](tests/architecture.rs): `domain` and `application` never depend on the
  framework, even transitively (`cargo metadata`); contexts never import each other; the domain uses
  only pure libraries.
- [`tests/contracts.rs`](tests/contracts.rs): the same port contracts run against the in-memory fakes
  and the Laravel adapters, including stale-version conflicts and unit-of-work rollback.
- [`tests/outbox.rs`](tests/outbox.rs): events are stored with the change, never for a rejected
  one, delivered after commit, and carry the request's correlation id.
- [`tests/openapi.rs`](tests/openapi.rs): every `/api` route is documented, and nothing else is.
- Property tests (`proptest`) for the value objects in [`core/domain/src/properties.rs`](core/domain/src/properties.rs).

## Starting a new project

`cleanstack new` creates a project in this architecture with the whole foundation and the `identity`
context, and none of the `sales` example:

```shell
cargo install cleanstack          # once; puts `cleanstack` on your PATH
cleanstack new shop               # then follow its "Next steps"
cleanstack new shop-api --api     # only an API: no pages, session login or Node
```

The project is assembled from this repository when the CLI is built: the files listed in
[`cli/templates/laravel-rust/template.manifest`](../../cli/templates/laravel-rust/template.manifest), minus the lines between skip marker comments
(and, with `--api`, the web code: [ADR 0006](docs/adr/0006-api-only-projects.md)),
plus [`cli/templates/laravel-rust/project/`](../../cli/templates/laravel-rust/project) (its README, glossary and context map). The
build fails if the example's vocabulary would leak, and an end-to-end test creates a project, runs
its formatting, lint and test suite, grows it with the generators and runs them again.

## Adding a module

The `cleanstack` CLI in [`cli/`](../../cli) generates code in this architecture ([ADR 0004](docs/adr/0004-project-cli.md)).
It only edits files, so it runs instantly, even when the project does not compile:

```shell
cargo install cleanstack                                # once; puts `cleanstack` on your PATH
cleanstack g scaffold invoice -c billing number total:int 'due_on:date?'  # the whole CRUD, from the domain to /api/invoices
cleanstack g scaffold invoice -c billing number --inertia  # also its pages: list, create, edit, delete
cleanstack g scaffold invoice -c billing --dry-run      # list the changes without writing
cleanstack g aggregate invoice -c billing number        # only the core: domain, use cases, adapters, migration
cleanstack g resource invoice -c billing                # only the /api unit of an existing aggregate (`--inertia` for pages)
cleanstack g context shipping                           # a context without aggregates yet
cleanstack g use-case approve_invoice -c billing        # a use case skeleton (`--query` for a read)
cleanstack g event invoice_paid -c billing              # a versioned integration event (`--version 2` beside v1)
cleanstack g consumer shipping --on billing.invoice_paid  # shipping reacts to billing's event, once per message
cleanstack upgrade                                      # what changed since the project's layout (cleanstack.toml)
cleanstack completions fish > ~/.config/fish/completions/cleanstack.fish  # or bash, zsh, elvish, powershell
```

Fields are `name:type`, with the types `string` (1 to 255 characters, the default), `text`, `int`,
`bool`, `date` and `uuid` (another aggregate's id), and `?` for an optional one (in quotes, as some shells
expand it: `'due_on:date?'`); in a terminal, the CLI asks for them when none are given, and a script gets a
single `name:string`. `cleanstack g scaffold` (or `g aggregate`, then `g resource`) gives the `Invoice`
aggregate a whole CRUD:

- **Domain:** id, a value object per `string` field, an `InvoiceDetails` struct with every field,
  coded errors, `create`, `update` and `remove`, with their events.
- **Application:** `CreateInvoice`, `GetInvoice`, `ListInvoices`, `UpdateInvoice` and `DeleteInvoice`
  (writes check `expected_version`), the `InvoiceRepository` and `InvoiceQueries` ports, and an
  in-memory fake their tests share.
- **Infrastructure:** the model, repository and queries, and the outbox publisher with versioned
  `invoice_created`, `invoice_updated` and `invoice_removed` events (or none, with `--events none`).
- **Edge:** a migration, the composition, and the `/api/invoices` unit (`index`, `store`, `show`,
  `update`, `destroy`, with OpenAPI), plus a feature test of the whole cycle (`--flat` puts the unit in
  `api/invoices/` instead of `api/billing/invoices/`).
- **Pages**, with `--inertia`: a unit in `src/http/handlers/web/` at `/invoices`, the React pages in
  `resources/js/pages/Billing/Invoices/`, and their test.

The generated names (`create_`, `get_`, `list_`, `update_`, `delete_`) are placeholders for a model
that has no language yet. As it gains one, rename them to the context's own verbs, as `identity` does
with `register_user` and `remove_user`: `create_invoice` may become `issue_invoice`, and
`delete_invoice` may become `void_invoice`. Published event types keep their names: they are a contract.

`cleanstack g event` appends an event to the context's `integration.rs`; `cleanstack g consumer` writes one file in
the reacting context's `consumers/` that reads the payload with its own type and runs an idempotent
job, plus its test. Generators never edit code you wrote: they create files, declare modules, append
to the end of a file, and rewrite what the CLI owns (`core/infrastructure/src/registry.rs`,
`src/http/registry.rs`, and each `consumers/mod.rs`). After adding, renaming or removing files by
hand, run `cleanstack sync`. They also add rows to the [glossary](docs/glossary.md) and the
[context map](docs/context-map.md), in both languages. Then:

1. `laravel migrate`, and `cargo test --workspace`.
2. Add a contract for the new repository in `core/application/src/testing/contract.rs`.
3. Describe the new terms and events in the rows waiting for them in the glossary and the context map.

Not every module needs this. Simple CRUD and admin screens may use the framework directly (see
ADR 0001, "When to use it").

## Conventions

- `<Name>Model` for framework models (`UserModel`), plain names for aggregates (`User`).
- Use cases take an `&Actor` and a `<Action>Command` or `<Action>Query`, and return an
  `<Action>Output`; responses never serialize a model.
- Writes run inside `UnitOfWork`; hash passwords before opening it.
- Every broken rule has a stable code; never change a published code.
- New decisions get an ADR from [`docs/adr/template.md`](docs/adr/template.md).
- [`AGENTS.md`](AGENTS.md) describes the layout and conventions for AI coding agents.

## Before production

- Replace every development credential (`compose.yaml`, seeded users) and keep secrets out of the repository.
- Serve over HTTPS; restrict CORS in `src/config/cors.rs` to your frontends.
- Review the permissions in the use cases for your domain; `/docs` is open to every signed-in user.
- `laravel reverb:start` is a development server (one process, state in memory, no scaling): don't
  run it in production. Point the `REVERB_*` variables at a WebSocket service that speaks the Pusher
  protocol instead, such as managed Reverb on Laravel Cloud, or set `BROADCAST_CONNECTION=log` to
  turn realtime updates off. The queue worker publishes the broadcasts, so it needs those variables.
- API tokens never expire in this example; add expiry or use an identity provider (OIDC).
- Outbox delivery is at least once: run every new consumer inside `inbox::once`, and alert on
  set-aside messages (`outbox_messages.failed_at IS NOT NULL`); `outbox:retry` sends them again.
- Build the image with `docker build .` and run one container per process (no command for the web
  server, then `queue:work` and `schedule:work`), plus `migrate --force` once per deploy.
  `docker compose --profile app up --build` runs that setup locally.

## License

MIT. See [LICENSE.md](LICENSE.md). Built on the Laravel for Rust application skeleton.
