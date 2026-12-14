# ADR 0004 — A standalone CLI creates projects and generates modules in this architecture

- **Status:** accepted
- **Date:** 2026-12-11
- 🇧🇷 [Versão em português](0004-project-cli.pt-BR.md)
- Builds on [ADR 0002](0002-ddd-tactical-patterns.md) and [ADR 0003](0003-integration-between-contexts.md)

## Context

`laravel make:module` scaffolded an aggregate across the four layers and proved its worth, but as
an application command it had limits:

- It ran inside the application, so the whole application compiled before any file was written,
  and a project that did not compile could not be scaffolded.
- It shipped in the production binary.
- It found where to insert code by matching source lines; rustfmt rewrapped one of those lines
  and the command failed on every project, unnoticed because its test used the old layout.
- `laravel new` creates projects from the official skeleton only; nothing creates a project in
  this architecture, so every new project starts by copying this repository and deleting the
  examples.

NestJS shows the experience we want: one CLI that creates a project (`nest new`) and grows it one
piece at a time (`nest generate module|resource|...`).

## Decision

1. **A standalone CLI**, the `cli/` crate of the cleanstack repository, beside this reference: **cleanstack** (crate and binary).
   The name does not start with "Laravel", as the Laravel trademark policy asks ("Do NOT use
   'Laravel' as the first word in your project name"); it is described as "Clean Architecture & DDD
   for Laravel Rust". It also leaves room for other frameworks (Axum, Actix): the domain and
   application layers already never depend on one, and a project's `cleanstack.toml` records the
   framework it is built on (`laravel-rust`, the only one so far). It edits files only and never depends on
   `laravel-rust`, which `tests/architecture.rs` checks.
2. **Built in five steps**, each usable on its own:
   1. Move the generators out of the application: `cleanstack generate context` and
      `cleanstack generate aggregate` (alias `g`), replacing `laravel make:module`.
   2. `cleanstack new <name>`: a project with the whole foundation (shared kernel, ports, outbox, inbox,
      HTTP edge, guard tests, CI, Dockerfile, ADRs) and the **`identity`** context as its base
      module, since the HTTP edge's `Actor` and authentication rely on users. No other module.
   3. `cleanstack g use-case` and `cleanstack g resource` (API handlers, routes, OpenAPI and feature tests;
      `--inertia` for pages).
   4. `cleanstack g event` (a versioned integration event and its catalog entry) and
      `cleanstack g consumer <context> --on <event>` (anticorruption layer, job and inbox).
   5. Generators also update the glossary and the context map.
3. **Generators never edit code a person wrote.** They create files, declare a module next to the
   other declarations (or at the end of the file), and rewrite two **registries** the CLI owns:
   `core/infrastructure/src/registry.rs` (which context delivers which outbox message, and which
   contexts follow other contexts' events) and `src/http/registry.rs` (every `/api` resource's
   routes and OpenAPI part, and every page unit's routes). `cleanstack sync` rebuilds them from reserved file names, as Next.js does:
   a context folder with a `delivery.rs` or `consumers.rs`; and, at any depth under
   `src/http/handlers/api/`, a folder with a `routes.rs` (`pub fn routes`) and an `openapi.rs`
   (`pub struct Api`), which is one **unit**, other file names being free. A unit is usually one
   resource (`api/billing/invoices/`, or `api/invoices/` with `--flat`), or a whole context that
   wires its own resources (`api/billing/`); `sync` does not look inside a unit. Adding, renaming or
   removing folders by hand needs only `cleanstack sync`. Pages follow the same rule under
   `src/http/handlers/web/`, where a unit is a folder with a `routes.rs`; `src/routes/web.rs` calls
   `registry::web_routes` once, inside the signed-in group. No comment in a project is required.
   An aggregate publishes through the outbox by default (`--events outbox`) or discards its events
   (`--events none`, the `DiscardEvents` adapter) until someone needs them.
4. **Safe by default.** A generator plans every change before writing; it refuses to overwrite,
   `--dry-run` lists the changes without writing, and rustfmt (and, for pages, the project's own
   Vite+ formatter when `node_modules` is there) formats what was written. Prompts appear only in a
   terminal, for what a command was not given (a project's name, an aggregate's fields): scripts
   never wait on one.
5. **Tested end to end.** Unit tests run the generators on a minimal fixture; an end-to-end test
   copies this reference, runs the generators and compiles the result (`cargo test -- --ignored` in
   `cli/`, also in CI).
6. **Libraries**, the ones the framework itself uses where possible: `clap` (derive) for the
   commands, `clap_complete` for shell completions (`cleanstack completions <shell>`), `heck` for names and
   `cliclack` for prompts. The templates are plain files with `{{placeholders}}`, and the project
   template is embedded by the build script, so neither `minijinja` nor `include_dir` was needed.
7. **Layout version.** A project's `cleanstack.toml` records the CLI that created it and the **layout**
   of the code the CLI generates, a number that grows whenever generated code starts to expect
   something older projects lack. Generators refuse a project with an older layout and point to
   `cleanstack upgrade`, which lists what changed and what to do by hand, rewrites the registries, and,
   with `--done`, records the new layout; a newer layout asks for a newer CLI.
8. **One source for the template.** `cleanstack new` copies this reference: the files listed in
   `cli/templates/laravel-rust/template.manifest` (an allowlist, so new example files stay out by themselves), without
   the lines between skip marker comments in shared files, plus `cli/templates/laravel-rust/project/`. The CLI's
   build script assembles it into the binary and fails when the example's vocabulary would leak;
   `cleanstack new` then refreshes the project's own `Cargo.lock` entries offline and formats the code.
   A published crate has no repository around it, so it carries the assembled template in
   `cli/template.bundle`, written before packaging by
   `CLEANSTACK_BUNDLE=$PWD/cli/template.bundle cargo build -p cleanstack`; `cargo install --git` builds from the
   repository and needs no bundle.

9. **CRUD by default.** `cleanstack g aggregate` gives an aggregate its whole CRUD (create, get, list,
   update and delete use cases, writes checked against `expected_version`, a shared in-memory fake),
   and `cleanstack g resource` its `/api` unit (`index`, `store`, `show`, `update`, `destroy`).
   `cleanstack g scaffold` runs both: the whole stack in one command.
10. **Events and consumers.** `cleanstack g event` appends a versioned integration event to the context's
    `integration.rs` (`--version 2` beside `V1`). `cleanstack g consumer <context> --on <context>.<event>`
    writes one file in the reacting context's `consumers/`: its own payload type (with no field until
    you add the ones you read, since a field the payload lacks fails the delivery), and a job run once
    per message through the inbox, plus its test. `sync` writes `consumers/mod.rs`.
11. **Fields.** `g aggregate` and `g scaffold` take the aggregate's fields as `name:type` (`string`,
    `text`, `int`, `bool`, `date`, `uuid`; `?` for an optional one; a single `name:string` by
    default). They reach every layer: a value object per `string` field (1 to 255 characters,
    trimmed, with its rule code), a `<Aggregate>Details` struct the aggregate is created and updated
    with, commands, outputs, model, migration, validation, OpenAPI and sample values in every test.
    `g resource` reads them back from the `Details` struct when none are given.
12. **Pages.** `--inertia` on `g resource` or `g scaffold` adds the resource's pages: a unit in
    `src/http/handlers/web/` (list, create, edit, delete, reusing the `/api` unit's input types),
    the React pages in `resources/js/pages/<Context>/<Resource>/` and their test.
13. **Documentation follows the code (step 5).** Generators add rows to the glossary (a section per
    context, a row per aggregate or use case) and the context map (a row per published event, and
    each consumer beside the event it reacts to), in both languages, finding each table by its
    heading; the person describes the terms in the business's words.

## Consequences

- Scaffolding is instant and works on a project that does not compile; the application binary
  no longer carries it.
- `laravel make:module` is gone: use `cleanstack g aggregate <aggregate> --context <context>`.
- A project generated before a layout change needs `cleanstack upgrade` before generating again.
- The registries belong to the CLI: editing them by hand is undone by the next `cleanstack sync`. Their
  order is alphabetical, and `/api` routes live next to their handlers rather than in `src/routes/`.
- This repository stays the readable reference; the CLI is the way to start new projects in the
  same architecture.

## Alternatives considered

- **Keep generators as application commands:** slow, impossible on a broken build, and shipped to
  production.
- **A package registering `make:*` commands in the application:** the same drawbacks, and it
  cannot create a project.
- **Contributing the generators to the framework:** they are too opinionated for the official
  skeleton; worth discussing once the CLI is stable.
- **Editing Rust with `syn`:** precise, but it drops comments and formatting.
- **Marker comments where code goes:** tried first; a deleted comment broke the generators, and
  users should not have to keep comments for a tool to work.
