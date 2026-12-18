# cleanstack

A monorepo: the `cleanstack` CLI and the reference applications it generates projects from.

- `cli/` — the CLI (own Cargo workspace). Templates: `cli/templates/core/` (domain and application, framework-free), `cli/templates/<framework>/` (infrastructure, HTTP edge, pages, the project template and its `template.manifest`). Its build script assembles the project template from `references/<framework>/`.
- `references/laravel-rust/` — the Laravel for Rust reference (own Cargo workspace, own `AGENTS.md`: read it before changing that code). Lines between `cleanstack:skip:start` and `cleanstack:skip:end` stay out of new projects.
- `references/axum/` — the Axum reference (ADR 0008), still the phase 1 foundation spike: no contexts or generators yet, and `cleanstack g` refuses Axum projects until phase 2.

## Commands

- Reference: `cd references/laravel-rust && cargo test --workspace` (PostgreSQL), `cargo clippy --workspace --all-targets -- -D warnings`, `npm run check`. Axum reference: `cd references/axum && cargo test`, same clippy.
- CLI: `cd cli && cargo test`; end to end (generates into copies of the reference and compiles them, PostgreSQL): `cargo test -- --ignored`.
- After changing the reference, run the CLI's end-to-end tests: they are what keeps templates and reference in step.

## Decisions

- Name: "cleanstack", described as "Clean Architecture & DDD for Laravel Rust"; never start a project name with "Laravel" (Laravel trademark policy).
- A change that breaks generated code bumps `layout` in `cli/src/layout.rs`, with notes for `cleanstack upgrade`.
- API-only projects (`cleanstack new --api`, `references/laravel-rust/docs/adr/0006-api-only-projects.md`): files in the manifest's `[web]` section and code between `cleanstack:web` markers stay out of them; a marker may name a replacement in `cli/templates/laravel-rust/api/`.
- MCP server (`cleanstack mcp`, `references/laravel-rust/docs/adr/0007-mcp-server.md`, Cargo feature `mcp`, on by default): commands live in `cli/src/actions.rs` and return an `Outcome`; nothing but `main.rs` may print to stdout, which carries the protocol. The argument structs serve both the command line and the tools.
- Organizing the core by context (`references/laravel-rust/docs/adr/0005-core-per-context.md`) is on hold: a prototype measured it, and the ADR says when to take it up.
- A change that CLI users notice goes into `CHANGELOG.md` and `CHANGELOG.pt-BR.md`; a release bumps `cli/Cargo.toml` and gets a `v<version>` tag. When new projects move to another framework version, add a row to "Framework versions" in `README.md` and `README.pt-BR.md`; the CLI's version never mirrors a framework's. `cli/package.sh` packages the crate and tries it; with `--publish`, it also publishes to crates.io, which is permanent.
- Docs are bilingual (English and `.pt-BR.md`).
