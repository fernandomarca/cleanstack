# ADR 0006 — Oferecer projetos só de API com `cleanstack new --api`

- **Status:** aceita
- **Data:** 2026-12-14
- 🇺🇸 [English version](0006-api-only-projects.md)
- Parte da [ADR 0001](0001-clean-architecture-core.pt-BR.md) e da [ADR 0004](0004-project-cli.pt-BR.md)

## Contexto

Todo projeto que o `cleanstack new` cria é full stack: páginas Inertia + React, login por sessão,
Vite e as rotas `/api` ao lado. Um projeto que só serve uma API (o backend de um app mobile, de
outro serviço) carrega um frontend que nunca roda: cerca de 1.800 linhas de código próprio
(páginas, handlers web, login por sessão e seus testes), o `package.json` com o lock e cerca de
360 MB de `node_modules`, um estágio Node no `Dockerfile`, um job de frontend na CI e as features
padrão `inertia` e `minijinja` do framework.

O núcleo não muda: `core/domain` e `core/application` nunca veem a web, e as rotas `/api` já
autenticam com o guard bearer `ApiTokens`, emitido por `POST /api/tokens` ou `user:token`. Três
coisas dependem da sessão hoje:

- **`/docs`** (Swagger UI e `openapi.json`) fica no grupo web, atrás do login.
- **A autorização de canais privados**, `POST /broadcasting/auth`, que o `routing.channels`
  sempre coloca no grupo web, onde lê o usuário da sessão.
- **A borda de identity:** os handlers de `/api/users` importam as entradas (`NewUser`,
  `ChangedUser`, `UserFilters`) e a consulta de listagem do handler web
  `src/http/handlers/users.rs`. Os geradores já fazem o contrário: uma página gerada importa as
  entradas da sua unidade `/api`.

Um protótipo (a referência sem a web, no `laravel-rust` 0.3) conferiu o caminho:

- O framework deixa registrar um `Channels` como um handler `POST` comum, então a autorização de
  canais funciona no grupo `api`, atrás de `Authenticate::via::<ApiTokens>()`.
- O `routing.routes(...)` registra rotas fora dos dois grupos, e a closure de rotas recebe a
  configuração, então o `/docs` pode ser registrado só quando `APP_ENV=local`.
- Com `default-features = false`, o projeto compila sem `inertia` e `minijinja`; o clippy fica
  limpo e 103 testes passam (a referência tem 130; os outros testam páginas, login e `/docs`).
- O lado Rust quase não encolhe (de 469 para 463 crates na árvore de dependências, de 208 para
  186 arquivos): o ganho é toda a cadeia do Node, não o tempo de compilação.

## Decisão

`cleanstack new <nome> --api` cria um projeto só de API; sem a flag, os projetos continuam full
stack.

- **Escolha registrada:** o `cleanstack.toml` ganha `stack = "api"`; sem `stack`, vale `"full"`,
  então projetos existentes não mudam nada.
- **O que fica de fora:** o frontend (`resources/`, `vite.config.ts`, `package.json` e o lock,
  `tsconfig.json`, a skill `inertia-frontend`), a borda web (`routes/web.rs`, os handlers
  `sessions`, `users` e `welcome`, o `HandleInertiaRequests`) e seus testes. O manifesto os lista
  numa seção `[web]`. Nos arquivos compartilhados, o código entre `cleanstack:web:start` e
  `cleanstack:web:end` também fica de fora (o guard de sessão, o grupo web, o estágio de assets do
  `Dockerfile`, o job de frontend da CI, as variáveis `VITE_*`). Onde a stack de API precisa de
  outro código no lugar, o marcador de início nomeia um stub em `cli/templates/laravel-rust/api/`
  que substitui o bloco.
- **O framework** é declarado com `default-features = false` e as features que o projeto usa.
- **O `/docs`** só é servido quando `APP_ENV=local`, fora dos dois grupos; produção não serve
  documentação, e o `tests/openapi.rs` mantém o documento em dia com as rotas.
- **Broadcast:** os canais também são autorizados em `POST /api/broadcasting/auth`, atrás do
  `ApiTokens`, nas duas stacks, para clientes mobile se inscreverem. A full stack mantém o
  `/broadcasting/auth` com sessão para o navegador.
- **A borda de identity se inverte na referência, nas duas stacks:** as entradas e a consulta de
  listagem vão para `src/http/handlers/api/identity/users/handlers.rs`, e o handler web as
  importa, como as páginas geradas.
- **Geradores:** num projeto de API, o `--inertia` é recusado com uma mensagem que explica o
  motivo, o `sync` não escreve `web_routes` e nenhuma formatação de páginas roda. O
  `cleanstack new --api` lista próximos passos sem `npm`.
- **Testes:** os testes de ponta a ponta criam, geram e compilam um projeto uma vez por stack.

Passar um projeto de uma stack para a outra fica fora do escopo: é uma mudança manual.

## Consequências

- Um projeto de API não tem a cadeia do Node: sem `npm install`, um `Dockerfile` de um estágio,
  dois jobs de CI em vez de três.
- O núcleo é o mesmo nas duas stacks, que é o ponto da ADR 0001: a escolha fica inteira na borda.
- Os projetos full stack ganham canais autorizados por token para clientes fora do navegador.
- A CLI ganha um segundo caminho pelo template: a seção `[web]`, os marcadores web e os stubs de
  substituição precisam acompanhar a referência. Os testes de ponta a ponta por stack pegam uma
  quebra; o tempo deles dobra.
- Com a ADR 0005, a matriz vira estrutura × stack (quatro combinações); aquela ADR deve planejar
  os testes já pensando nas duas stacks.
- Mover as entradas de identity muda a fundação dos projetos novos, mas não o código gerado, então
  o `layout` não sobe.

## Alternativas consideradas

- **Um guia para remover a web à mão:** barato, mas fica atrás da referência, e a CLI continuaria
  oferecendo `--inertia` a projetos que não podem usá-lo.
- **Uma segunda referência, `references/laravel-rust-api`:** tudo fora da web seria duplicado e se
  afastaria.
- **`/docs` público, ou atrás de basic auth, em produção:** público expõe toda a superfície da API;
  basic auth acrescenta uma segunda credencial para gerenciar. Só local é a menor superfície.
- **Projetos de API sem broadcast:** mais simples, mas o framework já aceita autorização de canais
  por token, e um cliente mobile é o motivo comum para um projeto só de API.
