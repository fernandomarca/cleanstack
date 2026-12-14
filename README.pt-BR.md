# cleanstack

🇺🇸 [English version](README.md)

Clean Architecture e DDD para frameworks web em Rust: uma CLI que cria projetos e os faz crescer um
bounded context por vez, e as aplicações de referência de onde ela aprende. Começa pelo
[Laravel for Rust](https://laravel.com/rust/docs/0.x); outros frameworks (Axum, Actix) podem vir
depois.

O cleanstack não é afiliado à Laravel nem endossado por ela.

```
cli/                       a CLI cleanstack (crate e binário `cleanstack`)
references/laravel-rust/   a aplicação de referência para o Laravel for Rust, e o template dos projetos novos
```

As camadas de domínio e de aplicação de toda referência nunca dependem de um framework; só a
infraestrutura e a borda HTTP dependem. É isso que permite uma CLI servir vários frameworks: em
`cli/templates/`, o `core/` guarda o que todo framework compartilha e o `laravel-rust/` o que é
específico dele.

## Começando

```shell
cargo install --path cli                    # coloca o `cleanstack` no PATH
cleanstack new loja                         # um projeto com a fundação e o contexto identity
cleanstack new loja-api --api               # ou só uma API: sem páginas, login por sessão nem Node (ADR 0006)
cd loja
cleanstack g scaffold invoice -c billing number total:int due_on:date? --inertia
```

O [README](references/laravel-rust/README.pt-BR.md) da referência explica a arquitetura, e as
[ADRs](references/laravel-rust/docs/adr) as decisões por trás dela; a
[ADR 0004](references/laravel-rust/docs/adr/0004-project-cli.pt-BR.md) descreve a CLI.

## Desenvolvimento

```shell
cd references/laravel-rust && cargo test --workspace      # a referência (precisa de PostgreSQL)
cd cli && cargo test                                        # a CLI contra fixtures
cd cli && cargo test -- --ignored                           # ponta a ponta: projeto novo e geradores
```

A CLI monta o template dos projetos a partir de `references/laravel-rust/` quando é compilada,
então uma mudança na referência e nos geradores entra no mesmo commit, e os testes de ponta a ponta
conferem os dois juntos.

## Origem

O cleanstack nasceu do [laravel-rust-clean](https://github.com/fernandomarca/laravel-rust-clean),
uma referência acadêmica que fica congelada na tag `v0.1.0-academic`.

## Licença

MIT, veja [LICENSE.md](LICENSE.md).
