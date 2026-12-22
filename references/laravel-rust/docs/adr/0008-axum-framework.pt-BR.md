# ADR 0008 — Oferecer o Axum como segundo framework com `cleanstack new --framework axum`

- **Status:** aceita — fases 1–3 entregues (2026-12-22); fase 4 pendente
- **Data:** 2026-12-17
- 🇺🇸 [English version](0008-axum-framework.md)
- Parte da [ADR 0001](0001-clean-architecture-core.pt-BR.md), da
  [ADR 0004](0004-project-cli.pt-BR.md) e da [ADR 0006](0006-api-only-projects.pt-BR.md)

## Contexto

O cleanstack gera projetos só no Laravel for Rust. A arquitetura foi desenhada para o framework
morar na borda: `core/domain` e `core/application` não dependem de framework nenhum, os stubs
compartilhados já vivem em `cli/templates/core/`, separados dos de
`cli/templates/laravel-rust/`, o `cleanstack.toml` já registra `framework` e o
`cli/src/layout.rs` já lista `FRAMEWORKS`. O README já declara a intenção: começar pelo Laravel
for Rust, e outros frameworks (Axum, Actix) podem seguir.

O Axum é o segundo framework natural: explícito e composável, é o que muita gente em Rust
procura, e ele quase não traz nada pronto. É aí que mora o trabalho: tudo o que o Laravel for
Rust entrega — ORM, sessões, filas, broadcast, console, migrations, Inertia — precisa de uma
crate escolhida ou de um adaptador pequeno nosso, com os mesmos nomes e o mesmo comportamento,
para o projeto parecer cleanstack nos dois frameworks.

O Axum estável atual é o 0.8.9; o 0.9 está em desenvolvimento, com breaking changes. As peças
de que a borda precisa também são 0.x (SeaORM, tower-sessions, apalis), então as versões ficam
fixadas no template e os upgrades seguem como os do laravel-rust já seguem: tabela de versões e
passos no changelog.

## Decisão

`cleanstack new <nome> --framework axum [--api]` cria um projeto no Axum 0.8, com os mesmos
recursos do projeto em Laravel for Rust. Sem a flag, os projetos continuam em Laravel for Rust,
e projetos existentes não mudam.

- **Um núcleo, duas referências.** Uma nova `references/axum/` traz os mesmos contextos de
  exemplo (`identity`, `sales`) e a mesma arquitetura. `core/domain` e `core/application` são
  idênticos, arquivo a arquivo, nas duas referências, gerados dos mesmos stubs de
  `cli/templates/core/`; uma checagem na CI compara as árvores e falha se divergirem. Os testes
  de contrato dos ports e os cenários de feature rodam contra os dois adaptadores.
- **A CLI despacha, não duplica.** Os geradores escolhem os stubs pelo `framework` do projeto
  (`cli/templates/axum/` ao lado de `cli/templates/laravel-rust/`); nomes, campos, plano de
  arquivos e registries continuam únicos. O `cli/build.rs` generaliza de um manifesto de
  template para um por framework. Os nomes de comando não mudam: `g scaffold`, `sync`,
  `migrate`, `queue:work`, `schedule:work`, `user:token`, `outbox:retry`, `outbox:prune`.
- **Dados com SeaORM.** SeaORM 2.0 (sobre SQLx 0.9) nos adaptadores de infraestrutura, pelo
  vocabulário próximo do Eloquent — entidades, query builder, paginador, relations e migrations
  em Rust — e pela transação ambiente: os repositórios continuam sem estado e nenhum executor
  atravessa os ports, então a unit of work propaga a `DatabaseTransaction` por `task_local`,
  com transações aninhadas via savepoint. As entidades são geradas pelos stubs do cleanstack,
  não pelo `sea-orm-cli`, e o `ActiveModel` não sai da infraestrutura. O outbox e o inbox mantêm
  tabelas e semântica; o `SKIP LOCKED` do relay e outros pontos finos usam statements crus na
  mesma conexão.
- **A autenticação mantém uma fonte de verdade só.** Sessões com `tower-sessions` (store em
  Redis no full stack), senhas com `argon2`, e um extractor `Actor` nosso (sessão ou bearer)
  alimentando os use cases, onde a autorização já mora. Os tokens de API mantêm o desenho atual
  (hash SHA-256, mostrado uma vez, lockout por e-mail e IP). Sem `axum-login`.
- **Inertia por um adaptador pequeno nosso.** O protocolo (headers, versão de assets, partial
  reloads, redirects 303) é implementado no template, com testes de protocolo, em vez de
  depender de crate jovem. As páginas React, o Vite e os stubs de página são compartilhados com
  a referência Laravel for Rust; só muda o handler que renderiza. O CSRF é um token por sessão,
  conferido em middleware nas rotas web.
- **Filas, scheduler e console.** `apalis` com Redis para os jobs, `lettre` para e-mail, um
  loop `schedule:work` nosso (ou `apalis-cron`) e subcomandos `clap` no binário do projeto. Um
  binário, vários processos, como hoje.
- **Validação e erros mantêm o formato.** Um extractor `Validated<T>` mapeia as falhas para o
  mesmo JSON 422 com erros por campo; o `ApplicationError` mantém códigos estáveis, paginação e
  correlation id. OpenAPI 3.1 e Swagger UI continuam no `utoipa`, em `/docs`.
- **Broadcast é paridade de semântica, numa fase posterior.** WebSockets do Axum com pub/sub
  Redis e canais privados com autorização equivalente; sem compatibilidade de protocolo com
  Pusher/Reverb, então o cliente JavaScript muda. Isso não bloqueia o primeiro lançamento Axum.
- **Fases.** (1) Spike de fundação: `references/axum` mínima (config, SeaORM, health, OpenAPI) e
  `--framework axum` gerando um projeto que compila. (2) Paridade só de API: os dois contextos
  completos, geradores para `--api`. (3) Paridade full stack: sessões, CSRF, o adaptador
  Inertia, páginas geradas. (4) Realtime, documentação bilíngue, tabela de versões, lançamento.
  As fases 1–3 foram entregues até 2026-12-22 (a fase 3 em quatro fatias: sessões, CSRF,
  Inertia, geradores); a fase 4 está pendente.
  Cada fase termina com a suíte da referência Axum verde, incluindo arquitetura, contratos e o
  teste de ponta a ponta da CLI — o mesmo critério que a referência Laravel for Rust já cumpre.

## Consequências

- O cleanstack vira uma ferramenta de arquitetura, não um gerador para um framework só: o mesmo
  núcleo, geradores e comandos num framework opinativo e num explícito.
- Uma segunda referência e um segundo conjunto de stubs para manter. A checagem de núcleo
  idêntico na CI e os contratos compartilhados fazem da paridade uma propriedade verificável,
  mas toda mudança de borda passa a ter duas casas, e os testes de ponta a ponta da CLI rodam
  uma vez por framework e stack.
- O SeaORM é uma camada sobre o SQLx: mais uma dependência para acompanhar, e o `ActiveModel`
  precisa ficar confinado à infraestrutura — os testes de arquitetura devem garantir isso, como
  já garantem que o núcleo não conhece framework.
- O adaptador Inertia e o broadcast por WebSocket são nossos para manter corretos; testes de
  protocolo não são opcionais, ou os bugs aparecem só no navegador.
- Mais dependências 0.x para acompanhar (Axum, SeaORM, tower-sessions, apalis). Fixar versões e a
  tabela de versões contêm isso, ao custo de trabalho de upgrade a cada lançamento.
- A versão de `layout` e as notas do `cleanstack upgrade` precisam cobrir o código gerado nos
  dois frameworks desde o primeiro lançamento Axum.

## Alternativas consideradas

- **SQLx puro em vez de SeaORM:** SQL explícito e gerador mais simples, mas a transação ambiente
  fica mais delicada (a transação do SQLx é um valor com `&mut`, exigindo `Arc<Mutex<...>>` e
  controle manual de savepoints) e as listagens com busca, paginação e relações viram SQL
  manual nos adaptadores.
- **Diesel em vez de SeaORM:** a melhor tipagem de schema, mas o `schema.rs` gerado e o
  `diesel-async` brigam com geradores que escrevem arquivos sem compilar o projeto.
- **Uma crate Inertia existente:** as crates Rust são jovens demais para fundar um template; o
  protocolo é pequeno o bastante para ser nosso.
- **`axum-login` para autenticação:** um segundo lugar decidindo quem é o actor, ao lado dos
  use cases.
- **Broadcast no protocolo Pusher:** replicar o protocolo do Reverb é um projeto à parte; a
  paridade de semântica atende os mesmos casos antes.
- **Um guia para portar um projeto à mão:** barato, mas fica atrás da referência, e a CLI
  continuaria gerando código Laravel for Rust em projetos Axum.
