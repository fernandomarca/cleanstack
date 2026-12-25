# Histórico de versões

🇺🇸 [English version](CHANGELOG.md)

O que muda para quem usa a CLI `cleanstack`. Para atualizar, rode de novo o comando de instalação:

```shell
cargo install cleanstack
cleanstack --version
```

Para instalar uma versão específica, informe-a, como `--version 0.2.0`.

## Não lançado

### Adicionado

- Projetos Axum ganham broadcasting realtime (ADR 0008, fase 4, primeira fatia),
  em paridade com os canais e payloads de evento da referência Laravel for Rust,
  mas sobre o protocolo WebSocket da própria aplicação — sem Pusher/Reverb e sem
  configurações `REVERB_*`. O `BROADCAST_CONNECTION=log`, o padrão, mantém o
  realtime desligado: publicar só registra no log e os upgrades WebSocket
  respondem `503` (`broadcast_unavailable`); o `BROADCAST_CONNECTION=redis` liga
  sobre Redis pub/sub no `REDIS_URL`, e qualquer outro valor é recusado na
  subida, pelo nome. Um projeto full-stack serve `/broadcasting/ws`, autenticado
  só pelo cookie de sessão e exigindo um `Origin` same-origin no handshake
  (um de outra origem ou ausente responde `403` `origin_forbidden`); todo
  projeto, incluindo um `--api` (que segue
  estritamente só-API: sem páginas, sessões nem Node, o `POST /login`
  respondendo `404`), serve `/api/broadcasting/ws`, autenticado só por token
  bearer. Não existe `/broadcasting/auth`: o cliente assina no próprio socket já
  autenticado (`{"type":"subscribe","channel":"private-users"}`), os canais
  privados são autorizados ali — `private-users` para qualquer usuário
  autenticado — e os eventos chegam como frames JSON `event` com os payloads da
  referência (só ids, sem e-mail nem nome), publicados pela entrega do outbox em
  qualquer processo que rode o relay (worker, scheduler, `outbox:relay`),
  at-least-once como os jobs. O frontend ganha um cliente próprio mínimo
  (`resources/js/realtime.ts`, sem dependência nova, reconectando com backoff
  exponencial com teto e reassinando), e a página `Users` assina por ele — os
  mesmos avisos e o mesmo reload parcial da referência — só enquanto o
  broadcasting está ligado, o que a prop compartilhada `broadcasting.enabled`
  do Inertia informa. O `cleanstack new --framework axum` escreve o módulo de
  broadcast, o handler e o `tests/broadcasting.rs` nos dois modos (a parte de
  sessão do teste só no full-stack), documenta o `BROADCAST_CONNECTION` no
  `.env.example` e o passa no `compose.yaml` (`redis` ao lado do Redis dele).

- Projetos Axum chegam à paridade full-stack com a referência Laravel for Rust: os
  geradores de páginas funcionam lá também — o `cleanstack g scaffold --inertia` e o
  `g resource --inertia` escrevem uma unidade `web/` com os handlers e rotas das
  páginas, as páginas React (Index, Create, Edit, dos stubs de página que os dois
  frameworks agora compartilham) e o teste delas, flat ou com contexto — e o
  `cleanstack sync` registra as unidades `web/` no `web_routes` do registry HTTP, por
  onde as próprias páginas de `users` da referência agora passam. Ao mesmo tempo, o
  `--api` fica estrito no Axum, como já era no Laravel for Rust: um projeto Axum
  só-API não tem páginas, login por sessão nem CSRF, Inertia nem assets, nem
  `tower-sessions` nem Node, e o `POST /login` responde `404`; o `--inertia` num
  projeto só-API é recusado nos dois frameworks. Projetos Axum full-stack mantêm as
  mesmas páginas, o mesmo frontend e o mesmo comportamento, e o `describe_project`
  informa a capability `inertia` para todo projeto full-stack.

- Projetos Axum ganham as páginas Inertia e seu frontend, em paridade com a referência
  Laravel for Rust: `Welcome` em `/`, `Auth/Login`, as telas de `Users` atrás da sessão
  e `Error` para um `403`/`404`/`500` web, renderizadas por um adaptador Inertia no
  próprio projeto (`src/http/inertia.rs`) — primeira visita como HTML com o page object
  embutido, visitas `X-Inertia` como JSON, `409` com `X-Inertia-Location` numa versão
  de assets desatualizada, partial reloads (`only`/`except`), `303` depois de mutações
  web, erros de validação web de volta como prop `errors` enquanto a `/api` mantém seu
  `422`, e as shared props da referência (`auth.user`, `name`, `status`). Login e
  logout redirecionam para visitas Inertia e continuam respondendo JSON para o resto.
  O frontend React + TypeScript + Tailwind (`resources/js`, Vite) constrói para
  `public/build`, servido pela própria borda Axum com o hash do manifest como versão
  de assets; o `npm run dev` roda o servidor, a fila e o Vite com HMR, e o
  `Dockerfile` constrói os assets dentro da imagem única, sem processo Node em
  produção (sem SSR ainda). O CSRF agora também protege a `/api` no estilo
  Sanctum: uma mutação autenticada pelo cookie de sessão precisa ecoar o token, um
  token bearer é isento. O `cleanstack new --framework axum` escreve as páginas e o
  frontend delas em projetos full-stack; um projeto `--api` não recebe nada da metade
  web (ver a entrada de paridade acima).

- Projetos Axum ganham proteção CSRF nas rotas web, como no grupo web do Laravel:
  o `GET /login` emite o token da sessão no cookie `XSRF-TOKEN` (legível por
  JavaScript, ao contrário do cookie de sessão), e requisições não seguras para
  `/login` e `/logout` precisam ecoá-lo no header `X-XSRF-TOKEN` ou
  `X-CSRF-TOKEN`, ou respondem `419` (`csrf_token_mismatch`) sem executar o
  handler. O login rotaciona o token, o logout limpa o cookie e métodos seguros
  são isentos.

- Projetos Axum ganham login e logout por sessão: `POST /login` e `POST /logout`
  abrem e encerram uma sessão no servidor em Redis (tower-sessions, `REDIS_URL`) atrás
  de um cookie assinado e `HttpOnly`, com os mesmos erros de credencial e o mesmo
  lockout de cinco falhas por minuto da emissão de tokens, e o cookie autentica as
  requisições `/api` como o mesmo actor de um token bearer. O `APP_KEY` assina o
  cookie: fora de `local` e `testing`, os endpoints de sessão respondem `503`
  (`app_key_unavailable`) até que um seja definido, em vez de assinar com uma chave
  fraca. O `cargo run -- key:generate` escreve um `APP_KEY` novo no `.env` do projeto,
  criando o arquivo se não existir e mantendo as outras variáveis, e o
  `cleanstack new --framework axum` agora o sugere nos próximos passos.

- `cleanstack new <nome> --framework axum` cria um projeto em Axum 0.8, conforme a ADR 0008:
  configuração por `.env`, a conexão com o banco, o núcleo `identity` (`core/domain` e
  `core/application`, os mesmos arquivos que um projeto Laravel for Rust recebe), sua
  infraestrutura SeaORM em `core/infrastructure` (a unit of work ambiente, o outbox
  transacional, o inbox idempotente), suas migrations em Rust na crate `migration` e sua
  borda HTTP com o mesmo contrato `/api` de um projeto Laravel for Rust: usuários em
  `/api/users`, tokens bearer emitidos e revogados em `/api/tokens` (mostrados uma vez,
  guardados como hash SHA-256, cinco tentativas falhas por e-mail e IP travam a emissão por
  um minuto), `/api/version`, `/api/health` e OpenAPI com Swagger UI em `/docs` enquanto
  `APP_ENV=local`. Sem `DATABASE_URL`, a aplicação continua respondendo health e versão, e
  as rotas que precisam do banco respondem `503` (`database_unavailable`); o lockout de
  tokens conta na memória do processo, então zera ao reiniciar. Um binário roda todos os
  processos com os nomes de comando da referência: `cargo run -- migrate`,
  `migrate:rollback`, `db:seed` (usuários de demonstração e o admin `test@example.com` /
  `password`), `user:token`, `outbox:relay`, `outbox:retry`, `outbox:prune`, `queue:work`
  e `schedule:work` (relay a cada minuto, prune diário). Os jobs são tipados e
  enfileirados no apalis com Redis — registrar um evento do outbox despacha seu relay
  depois do commit, e a entrega enfileira o e-mail de boas-vindas (lettre sobre SMTP, ou o
  driver de log enquanto `MAIL_MAILER=log`), os listeners de auditoria e os consumers dos
  outros contextos — e o `compose.yaml` mais um `Dockerfile` de uma imagem cobrem os
  serviços locais e a publicação. Os geradores funcionam em projetos Axum: o
  `cleanstack g scaffold`, `g aggregate`, `g resource`, `g context`, `g use-case`,
  `g event` e `g consumer` escrevem o mesmo núcleo que um projeto Laravel for Rust
  recebe, com adaptadores SeaORM, uma migration na crate `migration` e uma unidade
  `/api` por recurso, mantendo `docs/glossary.pt-BR.md` e `docs/context-map.pt-BR.md` (e
  as versões em inglês) em dia, e o `cleanstack sync` reescreve os registries a partir
  das pastas — roteamento do outbox, os consumers de cada contexto, os jobs de consumer
  da fila, a lista de migrations, e o registry HTTP com `API_ROUTES` e o merge do
  OpenAPI. Gerar páginas (`--inertia`) funciona em projetos Axum full-stack e é
  recusado nos `--api`, e os geradores `/api` funcionam nos dois (ver a entrada de
  paridade acima). O `describe_project` (MCP) informa o `framework` e as
  `capabilities` do projeto. Sem a flag, os projetos continuam em Laravel for Rust, sem
  mudança.

## 0.3.0 — 2026-12-16

Os projetos novos usam o laravel-rust 0.4.0. Os projetos criados com a 0.2.1 ou anterior, que estão no
laravel-rust 0.3, continuam funcionando com os geradores desta versão: o layout do código gerado continua
sendo o 2, então `cleanstack g` os aceita. Passar para a 0.4.0 fica a seu critério e exige os passos abaixo.

### Mudanças

- Os projetos novos começam no [laravel-rust 0.4.0](https://github.com/laravel/rust-framework/blob/v0.4.0/docs/upgrade.md).

### Como levar um projeto ao laravel-rust 0.4.0

1. No `Cargo.toml` da raiz do projeto, troque o requisito de `laravel-rust` de `"0.3"` para `"0.4"`.
   Só o `cargo update` não passa da 0.3 para a 0.4.
2. Rode `cargo update -p laravel-rust`.
3. Nos atributos `#[validate]`, passe um array a `one_of`, mesmo com um único valor: `one_of("admin", "member")`
   vira `one_of(["admin", "member"])`, e `one_of("draft")` vira `one_of(["draft"])`. Num projeto criado pela
   CLI, eles estão em `src/http/handlers/api/identity/users/handlers.rs`.
4. Em `src/http/guards.rs`, `RequestGuard::user` passa a receber `request: &mut Request` em vez de
   `request: &Request`. O guia oficial de atualização não cita essa mudança, e sem ela o projeto não compila.
5. Rode `cargo clippy --workspace --all-targets -- -D warnings` e `cargo test --workspace`.

Quem marcou "lembrar de mim" precisa entrar de novo quando a sessão expirar: os cookies antigos não têm
data de expiração, e a 0.4.0 a verifica.

Se o seu código usa ULID, `load_where` num modelo, `TypesenseEngine { .. }` ou as demais mudanças da
versão, siga o [guia oficial de atualização](https://github.com/laravel/rust-framework/blob/v0.4.0/docs/upgrade.md).

## 0.2.1 — 2026-12-15

### Correções

- Nos projetos novos, o teste que mantém os contextos separados (`tests/architecture.rs`) também enxerga
  imports agrupados. Antes, ele deixava passar `use domain::{identity::User, shared::RuleKind}` em outro
  contexto. Num projeto que você já tem, troque esse arquivo pelo [atual](https://github.com/fernandomarca/cleanstack/blob/main/references/laravel-rust/tests/architecture.rs),
  mantendo as verificações que você tiver acrescentado, e rode `cargo test --test architecture`.

### Mudanças

- O README dos projetos novos explica como instalar a CLI e como registrá-la em agentes de código.

## 0.2.0 — 2026-12-15

Projetos criados com a 0.1.0 não precisam mudar nada: o layout do código gerado continua sendo o 2.

### Novidades

- **No [crates.io](https://crates.io/crates/cleanstack)**: `cargo install cleanstack`. Se você instalou a 0.1.0
  pelo GitHub, o mesmo comando a substitui.
- **`cleanstack mcp`**: agentes de código, como o Claude Code, criam projetos e os fazem crescer por
  ferramentas MCP. A `describe_project` também mostra a eles os contextos, agregados e eventos de um
  projeto. Registre uma vez por computador:

  ```shell
  claude mcp add --scope user --transport stdio cleanstack -- cleanstack mcp
  ```

  O [README](README.pt-BR.md#agentes-de-código) cobre outros clientes, e a
  [ADR 0007](references/laravel-rust/docs/adr/0007-mcp-server.pt-BR.md), a decisão.
- **`cleanstack new .`** cria o projeto no diretório atual, se estiver vazio, com o nome dele.

### Mudanças

- O `cleanstack new <nome>` aceita um diretório que já existe, se estiver vazio. Um que tenha arquivos
  continua sendo recusado.
- O `cleanstack new` mostra o diretório que criou, em vez dos dois arquivos de registro.
- A CLI tem cerca do dobro das dependências, por causa do servidor MCP, e demora mais para instalar. O
  `cargo install` com `--no-default-features` deixa o servidor de fora.

## 0.1.0 — 2026-12-15

Primeira versão.

- O `cleanstack new` cria projetos full stack (Inertia + React) ou, com `--api`, só de API.
- O `cleanstack g` gera contextos, agregados, recursos `/api`, páginas, casos de uso, eventos de
  integração e consumidores.
- `cleanstack sync`, `cleanstack upgrade` e `cleanstack completions`.
