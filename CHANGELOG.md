# Changelog

🇧🇷 [Versão em português](CHANGELOG.pt-BR.md)

What changes for people who use the `cleanstack` CLI. To update, run the install command again:

```shell
cargo install cleanstack
cleanstack --version
```

To install a given version, add it, such as `--version 0.2.0`.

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
