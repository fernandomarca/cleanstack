# laravel-rust-clean

Boilerplate de [Laravel for Rust](https://laravel.com/rust/docs) com um **core em Clean Architecture e
DDD**: as regras de negócio ficam em crates sem dependência do framework, organizados por bounded
context, e o Laravel é detalhe de implementação.

🇺🇸 [Read in English](README.md)

> Projeto da comunidade. Não é afiliado nem endossado pelo Laravel.

## Por quê

O Laravel for Rust é produtivo: rotas, Inertia, ORM, filas e broadcasting prontos. Mas o estilo
padrão coloca as regras de negócio em handlers e models, então elas só podem ser testadas com banco
e mudam a cada mudança do framework.

Este boilerplate mantém tudo o que o Laravel oferece nas bordas e leva as regras para um core que o
compilador, e a suíte de testes, mantêm independente do framework:

```mermaid
flowchart LR
    app["src/ (app)<br/>rotas · handlers · Inertia · OpenAPI"] --> infra["core/infrastructure<br/>adaptadores · outbox"]
    app --> application
    infra --> application["core/application<br/>casos de uso · portas · Actor"]
    application --> domain["core/domain<br/>agregados · value objects · regras"]
```

| Crate | Contém | Depende do framework? |
| --- | --- | --- |
| `core/domain` | Agregados, value objects, eventos e regras de domínio, um módulo por bounded context | **Não**, nem indiretamente (testado) |
| `core/application` | Casos de uso (`Command` → `Output`), portas, `Actor`, fakes em memória e contratos das portas | **Não**, nem indiretamente (testado) |
| `core/infrastructure` | Adaptadores das portas: models, repositórios, consultas, unit of work, relógio, gerador de ids, outbox transacional | Sim |
| `src/` (`app`) | Rotas, handlers finos, páginas Inertia, composição, tradução de erros HTTP, OpenAPI | Sim |

Saiba mais: [ADR 0001](docs/adr/0001-clean-architecture-core.pt-BR.md) (camadas e custo),
[ADR 0002](docs/adr/0002-ddd-tactical-patterns.pt-BR.md) (padrões de DDD),
[ADR 0003](docs/adr/0003-integration-between-contexts.pt-BR.md) (integração entre contextos),
[ADR 0005](docs/adr/0005-core-per-context.pt-BR.md) (quando organizar o núcleo por contexto),
[ADR 0006](docs/adr/0006-api-only-projects.pt-BR.md) (projetos só de API),
[ADR 0007](docs/adr/0007-mcp-server.pt-BR.md) (a CLI para agentes de código, por MCP),
[context map](docs/context-map.pt-BR.md) e [glossário](docs/glossary.pt-BR.md).

## Arquitetura

O system design mostra os processos em execução, os crates e a regra de dependência, o fluxo de
escrita pelo outbox transacional e uma implantação de referência na AWS (sugestão, fora deste
repositório):

<a href="docs/system-design.svg">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/system-design-dark.svg">
    <img alt="System design" src="docs/system-design.svg">
  </picture>
</a>

A fonte é o [`docs/system-design.excalidraw`](docs/system-design.excalidraw): abra em
[excalidraw.com](https://excalidraw.com) ou na extensão do VS Code. Depois de editar, exporte de novo
como SVG para `docs/system-design.svg` (claro) e `docs/system-design-dark.svg` (escuro).

## O que vem incluído

Dois bounded contexts mostram cada padrão e cada recurso do framework dentro da arquitetura:

| | Onde |
| --- | --- |
| **Contexto `sales`**: o agregado `Order` com `OrderLine`s, `Money` em centavos, `Draft → Placed \| Cancelled` | [`core/domain/src/sales/`](core/domain/src/sales) |
| **Contexto `identity`**: `User` com papéis e o CRUD inteiro na sua própria linguagem (cadastrar, consultar, listar, atualizar, remover); só admins alteram usuários, ninguém remove nem rebaixa a si mesmo | [`core/domain/src/identity/`](core/domain/src/identity) |
| Identidade escolhida antes de gravar (UUIDv7 pela porta `IdGenerator`) | [`core/application/src/ports.rs`](core/application/src/ports.rs) |
| Concorrência otimista: `version` nos agregados, `expected_version` nos comandos, `409` em escrita desatualizada | [`core/application/src/sales/`](core/application/src/sales) |
| Autorização nos casos de uso por meio de um `Actor` | [`core/application/src/actor.rs`](core/application/src/actor.rs) |
| Códigos de erro estáveis (`sales.order_not_draft`, `conflict.stale_version`, …) em todo erro JSON | [`core/domain/src/shared/mod.rs`](core/domain/src/shared/mod.rs), [`src/http/errors.rs`](src/http/errors.rs) |
| Outbox transacional: eventos de integração versionados gravados com a mudança, entregues após o commit (um savepoint por mensagem), postos de lado após 10 falhas (`outbox:retry`) e limpos diariamente (`outbox:prune`) | [`core/infrastructure/src/outbox/`](core/infrastructure/src/outbox), [`docs/context-map.pt-BR.md`](docs/context-map.pt-BR.md#eventos-publicados) |
| Integração entre contextos: quando identity remove um usuário, sales cancela os rascunhos dele, por uma camada anticorrupção e um consumidor idempotente (inbox) | [`core/infrastructure/src/sales/consumers.rs`](core/infrastructure/src/sales/consumers.rs), [`core/infrastructure/src/inbox/`](core/infrastructure/src/inbox) |
| Preços vindos da lista de preços de sales (porta `PriceList`), nunca do cliente | [`core/application/src/sales/ports.rs`](core/application/src/sales/ports.rs) |
| Id de correlação da requisição levado aos jobs e às mensagens do outbox | [`src/http/middleware/correlation.rs`](src/http/middleware/correlation.rs) |
| E-mail de boas-vindas em fila, listeners de auditoria, broadcast WebSocket em canais privados (Reverb) | [`core/infrastructure/src/identity/`](core/infrastructure/src/identity), [`core/infrastructure/src/sales/`](core/infrastructure/src/sales) |
| Páginas Inertia + React (login, lista de usuários com busca, cadastro), login por sessão, tokens de API | [`resources/js/pages/`](resources/js/pages), [`src/http/handlers/`](src/http/handlers) |
| OpenAPI 3.1 com `utoipa` + Swagger UI em `/docs`, uma parte por bounded context | [`src/http/openapi.rs`](src/http/openapi.rs), [`src/http/handlers/api/`](src/http/handlers/api) |
| A CLI `cleanstack`, que gera contextos e agregados em todas as camadas | [`cli/`](../../cli) |
| Uma imagem de container para servidor web, worker da fila, agendador e migrations | [`Dockerfile`](Dockerfile), [`compose.yaml`](compose.yaml) |

## Requisitos

- Rust 1.99 ou mais novo
- Node.js 24 e npm
- Docker (para o PostgreSQL e o Redis do [`compose.yaml`](compose.yaml)), ou seus próprios PostgreSQL e Redis
- Opcional: o [Laravel CLI](https://laravel.com/rust/docs/installation). Sem ele, troque
  `laravel <comando>` por `cargo run -- <comando>`.

## Primeiros passos

```shell
git clone <url-do-seu-fork> minha-app && cd minha-app

docker compose up -d        # PostgreSQL na 5432, Redis na 6379
laravel key:generate        # cria o .env a partir do .env.example com um APP_KEY novo
npm install
laravel migrate
laravel db:seed             # membros de exemplo, o admin test@example.com / password e preços
laravel dev                 # servidor web, worker da fila e Vite
```

Abra <http://localhost:8000/login> e entre com `test@example.com` / `password`.

> A senha do seed e as credenciais do `compose.yaml` são só para desenvolvimento local.

O agendador entrega mensagens do outbox que tenham ficado para trás (por exemplo, após uma queda do
worker); rode `laravel schedule:work` em outro terminal para ativá-lo localmente.

### Atualização em tempo real (opcional)

A lista de usuários atualiza sozinha, e os clientes recebem as mudanças dos seus pedidos, via Laravel Reverb:

1. No `.env`, defina `BROADCAST_CONNECTION=reverb` e preencha `REVERB_APP_ID`, `REVERB_APP_KEY` e
   `REVERB_APP_SECRET` com valores seus (por exemplo `openssl rand -hex 16` para a chave e
   `openssl rand -hex 32` para o segredo).
2. Rode `laravel reverb:start` em outro terminal e reinicie o `laravel dev`, para o Vite ler a chave.

Clientes fora do navegador autorizam os canais privados em `POST /api/broadcasting/auth`, com o token
da API.

### A API

```shell
# Gera um token (exibido uma única vez; só o hash fica guardado)
TOKEN=$(curl -s -X POST http://localhost:8000/api/tokens -H "Accept: application/json" \
  -H "Content-Type: application/json" -d '{"email":"test@example.com","password":"password"}' | jq -r .token)
AUTH=(-H "Accept: application/json" -H "Content-Type: application/json" -H "Authorization: Bearer $TOKEN")

ORDER=$(curl -s -X POST http://localhost:8000/api/orders "${AUTH[@]}" -d '{"currency":"BRL"}' | jq -r .id)
curl -s -X POST http://localhost:8000/api/orders/$ORDER/lines "${AUTH[@]}" \
  -d '{"sku":"COFFEE-250G","quantity":2,"expected_version":1}'
curl -s -X POST http://localhost:8000/api/orders/$ORDER/placement "${AUTH[@]}" -d '{"expected_version":2}'
```

Erros que não são de um campo específico voltam como `{"message": "...", "code": "..."}`, por
exemplo `409 {"code": "conflict.stale_version"}`. Com login feito, navegue pela API inteira em
<http://localhost:8000/docs>.

## Testes

```shell
cargo test -p domain -p application   # o core: milissegundos, sem banco
cargo test --workspace                # tudo (precisa do PostgreSQL)
(cd ../../cli && cargo test -- --ignored)        # gera numa cópia do projeto e a compila
cargo clippy --workspace --all-targets -- -D warnings
npm run types:check && npm run check
```

Testes de proteção que vale conhecer:

- [`tests/architecture.rs`](tests/architecture.rs): `domain` e `application` nunca dependem do
  framework, nem indiretamente (`cargo metadata`); contextos nunca importam uns aos outros; o domínio
  usa só bibliotecas puras.
- [`tests/contracts.rs`](tests/contracts.rs): os mesmos contratos das portas rodam contra os fakes em
  memória e contra os adaptadores do Laravel, incluindo conflito de versão e rollback do unit of work.
- [`tests/outbox.rs`](tests/outbox.rs): eventos são gravados com a mudança, nunca com uma recusada,
  entregues após o commit e levam o id de correlação da requisição.
- [`tests/openapi.rs`](tests/openapi.rs): toda rota `/api` está documentada, e nada além delas.
- Testes de propriedade (`proptest`) dos value objects em [`core/domain/src/properties.rs`](core/domain/src/properties.rs).

## Começando um projeto novo

O `cleanstack new` cria um projeto nesta arquitetura com toda a fundação e o contexto `identity`, sem nada
do exemplo `sales`:

```shell
cargo install cleanstack          # uma vez; coloca o `cleanstack` no PATH
cleanstack new loja               # depois siga os "Next steps"
cleanstack new loja-api --api     # só uma API: sem páginas, login por sessão nem Node
```

O projeto é montado a partir deste repositório quando a CLI é compilada: os arquivos listados em
[`cli/templates/laravel-rust/template.manifest`](../../cli/templates/laravel-rust/template.manifest), sem as linhas entre os comentários marcadores de
exclusão (e, com `--api`, sem o código web: [ADR 0006](docs/adr/0006-api-only-projects.pt-BR.md)), mais [`cli/templates/laravel-rust/project/`](../../cli/templates/laravel-rust/project) (README, glossário e mapa de
contextos). O build falha se o vocabulário do exemplo vazar, e um teste de ponta a ponta cria um
projeto, roda formatação, lint e testes nele, o faz crescer com os geradores e roda tudo de novo.

## Adicionando um módulo

A CLI `cleanstack`, em [`cli/`](../../cli), gera código nesta arquitetura ([ADR 0004](docs/adr/0004-project-cli.pt-BR.md)).
Ela só edita arquivos, então roda na hora, mesmo quando o projeto não compila:

```shell
cargo install cleanstack                                # uma vez; coloca o `cleanstack` no PATH
cleanstack g scaffold invoice -c billing number total:int 'due_on:date?'  # o CRUD inteiro, do domínio até /api/invoices
cleanstack g scaffold invoice -c billing number --inertia  # e também as páginas: listar, criar, editar, apagar
cleanstack g scaffold invoice -c billing --dry-run      # lista as mudanças sem escrever
cleanstack g aggregate invoice -c billing number        # só o núcleo: domínio, casos de uso, adaptadores, migration
cleanstack g resource invoice -c billing                # só a unidade /api de um agregado que já existe (`--inertia` para as páginas)
cleanstack g context shipping                           # um contexto ainda sem agregados
cleanstack g use-case approve_invoice -c billing        # esqueleto de caso de uso (`--query` para leitura)
cleanstack g event invoice_paid -c billing              # um evento de integração versionado (`--version 2` ao lado da v1)
cleanstack g consumer shipping --on billing.invoice_paid  # shipping reage ao evento de billing, uma vez por mensagem
cleanstack upgrade                                      # o que mudou desde o layout do projeto (cleanstack.toml)
cleanstack completions fish > ~/.config/fish/completions/cleanstack.fish  # ou bash, zsh, elvish, powershell
```

Os campos são `nome:tipo`, com os tipos `string` (de 1 a 255 caracteres, o padrão), `text`, `int`,
`bool`, `date` e `uuid` (o id de outro agregado), e `?` para um opcional (entre aspas, porque alguns
shells expandem o caractere: `'due_on:date?'`); num terminal, a CLI pergunta por eles quando nenhum é dado, e um script recebe um
único `name:string`. O `cleanstack g scaffold` (ou `g aggregate` e depois `g resource`) dá ao agregado
`Invoice` um CRUD inteiro:

- **Domínio:** id, um value object por campo `string`, uma struct `InvoiceDetails` com todos os
  campos, erros com código, `create`, `update` e `remove`, com seus eventos.
- **Aplicação:** `CreateInvoice`, `GetInvoice`, `ListInvoices`, `UpdateInvoice` e `DeleteInvoice` (as
  escritas conferem `expected_version`), as portas `InvoiceRepository` e `InvoiceQueries`, e um fake em
  memória compartilhado pelos testes.
- **Infraestrutura:** o model, o repositório e as consultas, e o publicador no outbox com os eventos
  versionados `invoice_created`, `invoice_updated` e `invoice_removed` (ou nenhum, com `--events none`).
- **Borda:** uma migration, a composição e a unidade `/api/invoices` (`index`, `store`, `show`,
  `update`, `destroy`, com OpenAPI), mais um teste de feature do ciclo inteiro (`--flat` põe a unidade
  em `api/invoices/` em vez de `api/billing/invoices/`).
- **Páginas**, com `--inertia`: uma unidade em `src/http/handlers/web/` em `/invoices`, as páginas
  React em `resources/js/pages/Billing/Invoices/` e o teste delas.

Os nomes gerados (`create_`, `get_`, `list_`, `update_`, `delete_`) são provisórios, para um modelo
que ainda não tem linguagem própria. Quando ele ganhar uma, renomeie-os com os verbos do contexto,
como o `identity` faz com `register_user` e `remove_user`: `create_invoice` pode virar
`issue_invoice`, e `delete_invoice` pode virar `void_invoice`. Os tipos de evento publicados mantêm o
nome: são contrato.

O `cleanstack g event` acrescenta um evento no `integration.rs` do contexto; o `cleanstack g consumer` escreve um
arquivo em `consumers/` do contexto que reage, que lê o payload com um tipo próprio e roda um job
idempotente, mais o teste dele. Os geradores nunca editam o código que você escreveu: criam arquivos,
declaram módulos, acrescentam no fim de um arquivo e reescrevem o que pertence à CLI
(`core/infrastructure/src/registry.rs`, `src/http/registry.rs` e cada `consumers/mod.rs`). Depois de
criar, renomear ou apagar arquivos à mão, rode `cleanstack sync`. Eles também acrescentam linhas ao
[glossário](docs/glossary.pt-BR.md) e ao [context map](docs/context-map.pt-BR.md), nos dois idiomas.
Depois:

1. `laravel migrate` e `cargo test --workspace`.
2. Crie um contrato para o novo repositório em `core/application/src/testing/contract.rs`.
3. Descreva os termos e eventos novos nas linhas que esperam por eles no glossário e no mapa de
   contextos.

Nem todo módulo precisa disso. Cadastros simples e telas administrativas podem usar o framework
diretamente (veja a ADR 0001, "Quando usar").

## Convenções

- `<Nome>Model` para models do framework (`UserModel`), nomes simples para agregados (`User`).
- Casos de uso recebem um `&Actor` e um `<Ação>Command` ou `<Ação>Query`, e devolvem um
  `<Ação>Output`; respostas nunca serializam um model.
- Escritas rodam dentro do `UnitOfWork`; faça o hash de senhas antes de abri-lo.
- Toda regra quebrada tem um código estável; nunca mude um código já publicado.
- Decisões novas ganham uma ADR a partir do [`docs/adr/template.md`](docs/adr/template.md).
- O [`AGENTS.md`](AGENTS.md) descreve o layout e as convenções para agentes de código com IA.

## Antes de ir para produção

- Troque todas as credenciais de desenvolvimento (`compose.yaml`, usuários do seed) e mantenha
  segredos fora do repositório.
- Sirva por HTTPS; restrinja o CORS em `src/config/cors.rs` aos seus frontends.
- Revise as permissões dos casos de uso para o seu domínio; o `/docs` está aberto a todo usuário logado.
- `laravel reverb:start` é servidor de desenvolvimento (um processo, estado em memória, sem escalar):
  não o rode em produção. Aponte as variáveis `REVERB_*` para um serviço WebSocket que fale o
  protocolo Pusher, como o Reverb gerenciado da Laravel Cloud, ou defina `BROADCAST_CONNECTION=log`
  para desligar as atualizações em tempo real. Quem publica os broadcasts é o worker da fila, então
  ele precisa dessas variáveis.
- Os tokens de API não expiram neste exemplo; adicione validade ou use um provedor de identidade (OIDC).
- A entrega do outbox é "pelo menos uma vez": rode todo consumidor novo dentro de `inbox::once` e
  crie alerta para mensagens postas de lado (`outbox_messages.failed_at IS NOT NULL`); o
  `outbox:retry` as envia de novo.
- Gere a imagem com `docker build .` e rode um container por processo (sem comando para o servidor
  web, depois `queue:work` e `schedule:work`), mais `migrate --force` uma vez por deploy. O
  `docker compose --profile app up --build` monta esse cenário localmente.

## Licença

MIT. Veja [LICENSE.md](LICENSE.md). Construído sobre o skeleton de aplicação do Laravel for Rust.
