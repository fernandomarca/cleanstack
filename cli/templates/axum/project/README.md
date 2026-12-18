# {{project}}

🇧🇷 [Versão em português](README.pt-BR.md)

A cleanstack project on Axum, created with `cleanstack new {{project}} --framework axum`
([ADR 0008](https://github.com/fernandomarca/cleanstack/blob/main/references/laravel-rust/docs/adr/0008-axum-framework.md)).
This is the foundation spike: configuration from `.env`, the SeaORM connection, a health
endpoint at `/api/health`, and OpenAPI 3.1 with Swagger UI at `/docs`. The bounded contexts and
the generators arrive in the next phases; `cleanstack g` says so until they do.

```shell
cp .env.example .env   # set DATABASE_URL when the first context needs a database
cargo run              # http://127.0.0.1:8000/api/health and /docs
cargo test
```
