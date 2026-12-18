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

- `cleanstack new <name> --framework axum` creates a project on Axum 0.8: the foundation spike
  of ADR 0008 (configuration from `.env`, the SeaORM connection, `/api/health`, OpenAPI with
  Swagger UI at `/docs`). The contexts and generators arrive in phase 2; until then `cleanstack g`
  refuses Axum projects with a message saying so. Without the flag, projects stay on Laravel
  for Rust, unchanged.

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
