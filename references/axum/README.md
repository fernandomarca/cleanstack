# Axum reference

🇧🇷 [Versão em português](README.pt-BR.md)

The Axum reference application cleanstack generates projects from, per
[ADR 0008](../laravel-rust/docs/adr/0008-axum-framework.md). It is a **spike** (phase 1): the
foundation only — configuration from `.env`, the SeaORM connection, a health endpoint at
`/api/health`, and OpenAPI 3.1 with Swagger UI at `/docs`. The `identity` and `sales` contexts,
the generators, sessions and Inertia arrive in the later phases the ADR describes; until then
`cleanstack g` refuses Axum projects with a message saying so.

```shell
cp .env.example .env   # DATABASE_URL is optional for now
cargo run              # http://127.0.0.1:8000/api/health and /docs
cargo test
```

`cleanstack new <name> --framework axum` writes a project from this reference, through
`cli/templates/axum/template.manifest`, the same way the Laravel for Rust reference feeds
`cleanstack new`.
