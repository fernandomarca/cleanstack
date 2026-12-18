# cleanstack

Clean Architecture & DDD for Laravel Rust: a CLI that creates
[Laravel for Rust](https://laravel.com/rust/docs) projects — or
[Axum](https://docs.rs/axum) ones, with `--framework axum` — and grows them one bounded
context at a time.

cleanstack is not affiliated with or endorsed by Laravel.

```shell
cargo install cleanstack

cleanstack new shop             # Inertia + React pages, session login and /api
cleanstack new shop-api --api   # or only an API
cleanstack new shop-axum --framework axum --api   # the same core and /api, on Axum

cd shop
npm install
cleanstack g scaffold invoice -c billing number total:int 'due_on:date?' --inertia
```

It needs Rust 1.99 or later; the projects also need PostgreSQL and Redis (each brings a
`compose.yaml`), and full-stack ones Node.js 24.

Coding agents can use the same commands as MCP tools. In Claude Code:

```shell
claude mcp add --scope user --transport stdio cleanstack -- cleanstack mcp
```

- [Getting started and every command](https://github.com/fernandomarca/cleanstack#getting-started)
  ([em português](https://github.com/fernandomarca/cleanstack/blob/main/README.pt-BR.md))
- [Changelog](https://github.com/fernandomarca/cleanstack/blob/main/CHANGELOG.md)
- [The architecture of the projects](https://github.com/fernandomarca/cleanstack/blob/main/references/laravel-rust/README.md)

MIT licensed.
