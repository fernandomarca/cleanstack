# cleanstack

🇧🇷 [Versão em português](README.pt-BR.md)

Clean Architecture & DDD for Rust web frameworks: a CLI that creates projects and grows them one
bounded context at a time, and the reference applications it learns from. It starts with
[Laravel for Rust](https://laravel.com/rust/docs/0.x); other frameworks (Axum, Actix) may follow.

cleanstack is not affiliated with or endorsed by Laravel.

```
cli/                       the cleanstack CLI (crate and binary `cleanstack`)
references/laravel-rust/   the reference application for Laravel for Rust, and the template of new projects
```

The domain and application layers of every reference never depend on a framework; only
infrastructure and the HTTP edge do. That is what lets one CLI serve several frameworks: in
`cli/templates/`, `core/` holds what every framework shares and `laravel-rust/` what is specific to
it.

## Getting started

```shell
cargo install --path cli                    # puts `cleanstack` on your PATH
cleanstack new shop                         # a project with the foundation and the identity context
cleanstack new shop-api --api               # or only an API: no pages, session login or Node (ADR 0006)
cd shop
cleanstack g scaffold invoice -c billing number total:int due_on:date? --inertia
```

The reference's [README](references/laravel-rust/README.md) explains the architecture, and its
[ADRs](references/laravel-rust/docs/adr) the decisions behind it; [ADR 0004](references/laravel-rust/docs/adr/0004-project-cli.md)
describes the CLI.

## Development

```shell
cd references/laravel-rust && cargo test --workspace      # the reference (needs PostgreSQL)
cd cli && cargo test                                        # the CLI against fixtures
cd cli && cargo test -- --ignored                           # end to end: new project and generators
```

The CLI assembles the project template from `references/laravel-rust/` when it is built, so a
change to the reference and to the generators lands in the same commit, and the end-to-end tests
check them together.

## Origin

cleanstack grew out of [laravel-rust-clean](https://github.com/fernandomarca/laravel-rust-clean),
an academic reference that stays frozen at its `v0.1.0-academic` tag.

## License

MIT, see [LICENSE.md](LICENSE.md).
