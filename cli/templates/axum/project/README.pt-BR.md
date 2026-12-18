# {{project}}

🇺🇸 [English version](README.md)

Um projeto cleanstack em Axum, criado com `cleanstack new {{project}} --framework axum`
([ADR 0008](https://github.com/fernandomarca/cleanstack/blob/main/references/laravel-rust/docs/adr/0008-axum-framework.pt-BR.md)).
Este é o spike de fundação: configuração por `.env`, a conexão SeaORM, um endpoint de health em
`/api/health` e OpenAPI 3.1 com Swagger UI em `/docs`. Os contextos delimitados e os geradores
chegam nas próximas fases; até lá, o `cleanstack g` avisa isso.

```shell
cp .env.example .env   # defina DATABASE_URL quando o primeiro contexto precisar de banco
cargo run              # http://127.0.0.1:8000/api/health e /docs
cargo test
```
