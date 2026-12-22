# cleanstack

🇧🇷 [Versão em português](README.pt-BR.md)

Clean Architecture & DDD for Rust web frameworks: a CLI that creates projects and grows them one
bounded context at a time, and the reference applications it learns from. It starts with
[Laravel for Rust](https://laravel.com/rust/docs/0.x) by default, or on [Axum](https://docs.rs/axum) with `--framework axum` (ADR 0008: the same core and `/api` contract, SeaORM infrastructure, session login, CSRF, Inertia pages and their generators, with `--api` strictly API-only there too); other frameworks (Actix) may follow.

cleanstack is not affiliated with or endorsed by Laravel.

```
cli/                       the cleanstack CLI (crate and binary `cleanstack`)
references/laravel-rust/   the reference application for Laravel for Rust, and the template of new projects
references/axum/           the reference application for Axum (ADR 0008), likewise
```

The domain and application layers of every reference never depend on a framework; only
infrastructure and the HTTP edge do. That is what lets one CLI serve several frameworks: in
`cli/templates/`, `core/` holds what every framework shares and `laravel-rust/` what is specific to
it.

## Getting started

### Requirements

- Rust 1.99 or later
- Docker (each project brings a `compose.yaml`), or your own PostgreSQL and Redis
- Node.js 24 and npm, only for full-stack projects
- Optional: the [Laravel CLI](https://laravel.com/rust/docs/installation). Without it, replace
  `laravel <command>` with `cargo run -- <command>`, and `laravel dev` with `npm run dev`.

### Install the CLI

```shell
cargo install cleanstack
```

Run it again to update; the [changelog](CHANGELOG.md) says what each version brings. From a clone of
this repository, use `cargo install --path cli`.

### Framework versions

cleanstack has its own version numbers: they follow changes to the CLI, not to a framework. This is the
framework version that new projects start on:

| cleanstack | Laravel for Rust (`laravel-rust`) |
|---|---|
| 0.3.0 | 0.4 |
| 0.1.0 to 0.2.1 | 0.3 |

Updating the CLI does not change the projects you already have, and its generators keep working in those
on `laravel-rust` 0.3. To move one to 0.4, follow the steps in the [changelog](CHANGELOG.md#moving-a-project-to-laravel-rust-040).

### A full-stack project

Inertia + React pages, session login and the `/api` routes:

```shell
cleanstack new shop && cd shop
docker compose up -d        # PostgreSQL on 5432, Redis on 6379
laravel key:generate        # creates .env with a fresh APP_KEY
npm install                 # before the generators: they format pages with the project's formatter

cleanstack g scaffold invoice -c billing number total:int 'due_on:date?' --inertia

laravel migrate
laravel db:seed             # sample members and the admin test@example.com / password
laravel dev                 # web server, queue worker and Vite
```

Sign in at <http://localhost:8000/login> with `test@example.com` / `password`, then open
<http://localhost:8000/invoices>.

### An API-only project

No pages, session login or Node ([ADR 0006](references/laravel-rust/docs/adr/0006-api-only-projects.md)):

```shell
cleanstack new shop-api --api && cd shop-api
docker compose up -d
laravel key:generate

cleanstack g scaffold invoice -c billing number total:int 'due_on:date?'

laravel migrate
laravel db:seed
cargo run                   # the web server; run `cargo run -- queue:work` in another terminal
```

In another terminal, issue a token for the seeded admin and call the API with it:

```shell
laravel user:token test@example.com
curl http://localhost:8000/api/invoices -H "Authorization: Bearer <token>"
```

The API's documentation is at <http://localhost:8000/docs> while `APP_ENV=local`.

### Commands

| Command | What it does |
|---|---|
| `cleanstack new <name> [--api]` | Creates a project with the foundation and the `identity` context; `.` as the name uses the current directory, when empty |
| `cleanstack g scaffold <aggregate> [fields] -c <context> [--inertia]` | The whole CRUD, from the domain to `/api`, and its pages with `--inertia` |
| `cleanstack g aggregate <aggregate> [fields] -c <context>` | Only the core: domain, use cases, adapters and migration |
| `cleanstack g resource <aggregate> -c <context> [--inertia]` | The `/api` routes of an existing aggregate |
| `cleanstack g context <context>` | A bounded context without aggregates yet |
| `cleanstack g use-case <action> -c <context> [--query]` | A use case skeleton |
| `cleanstack g event <event> -c <context> [--version N]` | A versioned integration event |
| `cleanstack g consumer <context> --on <context>.<event>` | A context's reaction to another's event |
| `cleanstack sync` | Rewrites the registries after you add, rename or remove files by hand |
| `cleanstack upgrade [--done]` | What changed since the project's layout |
| `cleanstack mcp` | Serves these commands to coding agents (see below) |
| `cleanstack completions <shell>` | The completion script for bash, zsh, fish, elvish or powershell |

Fields are `name:type`: `string` (the default), `text`, `int`, `bool`, `date` or `uuid`, and `?` for
an optional one, in quotes because some shells expand it. Add `--dry-run` to a generator to list
the changes without writing them, and `--help` to any command for its options.

### Coding agents

`cleanstack mcp` gives agents the commands above as [MCP](https://modelcontextprotocol.io) tools, plus
`describe_project`, which lists a project's contexts, aggregates and events
([ADR 0007](references/laravel-rust/docs/adr/0007-mcp-server.md)). Register it once, for every project
on your computer; in Claude Code:

```shell
claude mcp add --scope user --transport stdio cleanstack -- cleanstack mcp
```

In other clients, register a stdio server with the command `cleanstack` and the argument `mcp`. Then
ask, for example, "create a shop project with cleanstack and add an invoice with number and total to
billing". The tools only edit files: the agent runs migrations and tests with its own permissions.

To install the CLI without the server and its dependencies, add `--no-default-features` to
`cargo install`.

### Learn more

The reference's [README](references/laravel-rust/README.md) explains the architecture, and its
[ADRs](references/laravel-rust/docs/adr) the decisions behind it; [ADR 0004](references/laravel-rust/docs/adr/0004-project-cli.md)
describes the CLI.

## Development

```shell
cd references/laravel-rust && cargo test --workspace      # the reference (needs PostgreSQL)
cd references/axum && cargo test --workspace              # the Axum reference (PostgreSQL and Redis)
cd references/axum && npm ci && npm run build             # its frontend, served from public/build
cd cli && cargo test                                        # the CLI against fixtures
cd cli && cargo test -- --ignored                           # end to end: new project and generators
```

The CLI assembles the project templates from the references when it is built, so a
change to the reference and to the generators lands in the same commit, and the end-to-end tests
check them together.

## Origin

cleanstack grew out of [laravel-rust-clean](https://github.com/fernandomarca/laravel-rust-clean),
an academic reference that stays frozen at its `v0.1.0-academic` tag.

## License

MIT, see [LICENSE.md](LICENSE.md).
