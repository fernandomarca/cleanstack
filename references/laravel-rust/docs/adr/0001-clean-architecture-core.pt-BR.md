# ADR 0001 — Core em camadas (Clean Architecture) com o Laravel for Rust como detalhe

- **Status:** aceita para módulos com regra de negócio real
- **Data:** 2026-12-10
- 🇺🇸 [English version](0001-clean-architecture-core.md)
- Complementada pela [ADR 0002](0002-ddd-tactical-patterns.pt-BR.md)

## Contexto

O Laravel for Rust (Inertia, filas, broadcasting) coloca, por padrão, a regra de negócio em
handlers e models (`#[model]`), o que acopla as regras ao banco e ao HTTP. Para domínios com regra
de negócio real (precificação, cobrança, agendamento, conformidade), queremos regras testáveis sem
banco e independentes do framework.

## Decisão

Um workspace Cargo com três crates em `core/`, mais o crate da aplicação (`src/`):

| Crate | Responsabilidade | Pode depender de |
| --- | --- | --- |
| `core/domain` | Entidades, value objects, eventos e regras de domínio | só bibliotecas puras (`thiserror`, `uuid`, `jiff`) |
| `core/application` | Casos de uso, portas (traits), `Page<T>`, `Actor` | `domain`, `serde`, `utoipa`, `thiserror`, `tracing`, `uuid`, `jiff` |
| `core/infrastructure` | Adaptadores das portas com o Laravel; `<Nome>Model`; eventos, jobs e listeners do framework | `application`, `domain`, `laravel-rust` |
| `src/` (`app`) | Rotas, handlers, Inertia, composição (`use_cases/`, um módulo por contexto), tradução de erros (`http/errors.rs`), OpenAPI (`http/openapi.rs`) | todos |

Convenções:

- Cada caso de uso recebe `<Ação>Command` (ou `<Ação>Query`) e devolve `<Ação>Output`; a resposta
  HTTP serializa o `Output`, nunca o model do framework.
- Leituras passam por portas de consulta (`UserQueries`) que devolvem resumos (`UserSummary`), sem
  carregar entidades.
- Escritas rodam dentro da porta `UnitOfWork` (implementada com `db::transaction`); o framework só
  entrega jobs, broadcasts e listeners após o commit.
- Fakes e checagens de contrato das portas ficam em `application::testing` (feature `testing`); a
  mesma checagem roda contra o fake e contra o adaptador real.
- `tests/architecture.rs` falha se `domain` ou `application` citarem o framework;
  `tests/infrastructure_discovery.rs` falha se `src/app.rs` deixar de chamar
  `services.discover("infrastructure")`; `tests/openapi.rs` falha se as rotas `/api` e o documento
  OpenAPI divergirem.

## Consequências

Positivas:

- Regras do domínio e dos casos de uso testadas em milissegundos, sem banco.
- Trocar banco, fila ou transporte WebSocket afeta só `infrastructure`.
- O contrato da API é explícito (`Output`): colunas novas da tabela nunca vazam para o cliente.

Negativas (medidas no módulo `users`):

- Cerca de 12× mais código de produção que a versão direta com o framework (358 contra 30 linhas
  para cadastro e exclusão), mais mapeamento entre `UserModel`, `User`, `Command` e `Output`.
- 1 a 2 consultas extras por operação de escrita (recarregar entidades e models).
- Perde-se o route model binding e o `fills = Model` nos inputs.
- Limitações do compilador com `async` genérico e `Send`: a porta `UnitOfWork` usa futures boxed
  (`BoxFuture`) para que os handlers continuem `Send` (rust-lang/rust#100013).
- Mudar um `Output` muda o contrato da API; versões de API exigirão DTOs próprios na camada HTTP.

## Quando usar

Use o core para módulos com regra de negócio relevante. Cadastros simples e telas administrativas
podem usar o framework diretamente, sem portas nem repositórios especulativos.
