# Referência Axum

🇺🇸 [English version](README.md)

A aplicação de referência em Axum a partir da qual o cleanstack gera projetos, conforme a
[ADR 0008](../laravel-rust/docs/adr/0008-axum-framework.pt-BR.md). É um **spike** (fase 1): só a
fundação — configuração por `.env`, a conexão SeaORM, um endpoint de health em `/api/health` e
OpenAPI 3.1 com Swagger UI em `/docs`. Os contextos `identity` e `sales`, os geradores, as
sessões e o Inertia chegam nas fases seguintes que a ADR descreve; até lá, o `cleanstack g`
recusa projetos Axum com uma mensagem dizendo isso.

```shell
cp .env.example .env   # DATABASE_URL é opcional por enquanto
cargo run              # http://127.0.0.1:8000/api/health e /docs
cargo test
```

O `cleanstack new <nome> --framework axum` escreve um projeto a partir desta referência, pelo
`cli/templates/axum/template.manifest`, do mesmo jeito que a referência Laravel for Rust alimenta
o `cleanstack new`.
