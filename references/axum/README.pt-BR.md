# Referência Axum

🇺🇸 [English version](README.md)

A aplicação de referência em Axum a partir da qual o cleanstack gera projetos, conforme a
[ADR 0008](../laravel-rust/docs/adr/0008-axum-framework.pt-BR.md). A fase 2 (paridade só-API) está de pé:
a fundação do spike da fase 1 — configuração por `.env`, a conexão com o banco, um endpoint
de health em `/api/health` e OpenAPI 3.1 com Swagger UI em `/docs` — agora tem o núcleo,
`core/domain` e `core/application`, idêntico arquivo a arquivo ao da referência Laravel for
Rust (um teste mantém isso), com o contexto `identity` e o contexto de exemplo `sales`, a
infraestrutura SeaORM deles em `core/infrastructure` (entidades e adaptadores dos dois
contextos, a unit of work ambiente, que se propaga por um `task_local` e aninha por
savepoint, o outbox transacional com seu relay, o inbox idempotente), migrations em Rust na
crate `migration`, na mesma sequência das da referência Laravel for Rust, e a borda HTTP: o
mesmo contrato `/api` da referência — recursos de usuários e pedidos, tokens bearer
emitidos e revogados em `/api/tokens`, login e logout por sessão em `/login` e
`/logout` (sessões no servidor em Redis via tower-sessions, cookie assinado e
`HttpOnly`, os mesmos erros de credencial e o mesmo lockout de cinco falhas da
emissão de tokens, e o cookie autenticando como o mesmo actor de um token bearer),
proteção CSRF nessas rotas web, como no grupo web do Laravel — o `GET /login`
seguro emite o token da sessão no cookie `XSRF-TOKEN`, legível por JavaScript,
ao contrário do cookie de sessão, e requisições não seguras precisam ecoá-lo no
header `X-XSRF-TOKEN` ou `X-CSRF-TOKEN`, ou respondem `419`
(`csrf_token_mismatch`) sem executar o handler; o login rotaciona o token, o
logout limpa o cookie, métodos seguros são isentos e `/api` fica fora da
verificação — os mesmos status, JSON de erro com códigos
estáveis, erros `422` por campo, paginação e correlation ids — com handlers finos em
unidades `src/http/handlers/api/<contexto>/<recurso>/` ligadas por `src/http/registry.rs`
e a raiz de composição em `src/use_cases/`.

Um binário, vários processos, com os nomes de comando da referência. Sem subcomando, ele
serve HTTP; `cargo run -- <comando>` roda o console (`src/console/`, clap): `migrate`,
`migrate:rollback`, `db:seed` (usuários de demonstração e o admin `test@example.com` /
`password`, mais os preços do exemplo), `user:token <email>`, `outbox:relay`,
`outbox:retry [--id]`, `outbox:prune [--days]`, `queue:work`, `schedule:work` e `list`.
O `key:generate` escreve um `APP_KEY` novo no `.env` (criando o arquivo se não
existir, mantendo as outras variáveis): a chave assina o cookie de sessão e é
obrigatória fora de `local` e `testing` — sem ela ali,
`/login` e `/logout` respondem `503` (`app_key_unavailable`) em vez de assinar com
uma chave fraca, enquanto `local` e `testing` usam uma chave efêmera, cujas sessões
não sobrevivem a um reinício. Os
jobs são tipados e enfileirados no apalis com Redis (`QUEUE_CONNECTION=redis`,
`REDIS_URL`; `memory` os mantém no processo, para testes): registrar um evento do outbox
despacha o job de relay depois do commit, a entrega enfileira o e-mail de boas-vindas
(lettre sobre SMTP, ou o driver de log enquanto `MAIL_MAILER=log`), os listeners de
auditoria e os consumers dos outros contextos, cada um com as tentativas e o backoff da
referência, e o correlation id viaja request → outbox → job → logs. O scheduler é um loop
pequeno nosso: `outbox:relay` a cada minuto e `outbox:prune` diário, seguro ao lado de uma
segunda réplica porque o relay trava com `SKIP LOCKED`. O `compose.yaml` sobe PostgreSQL e
Redis (e, com `--profile app`, a imagem de produção como web, worker, scheduler e um
migrate único); o `Dockerfile` constrói uma imagem cujo comando escolhe o processo. Os
geradores escrevem este formato: o `cleanstack g scaffold` e seus irmãos geram o núcleo
compartilhado com adaptadores SeaORM, uma migration na crate `migration` e uma unidade
`/api` por recurso, e o `cleanstack sync` reescreve os registries (roteamento do outbox,
rotas `/api` e `API_ROUTES`, a lista de migrations, os jobs de consumer da fila) a partir
das pastas. As páginas (`--inertia`) são a fase 3, e a entrega despacha jobs em vez de
broadcasts.

Dois comportamentos da borda merecem atenção. Sem `DATABASE_URL` (ou com o banco
inalcançável na subida), a aplicação continua respondendo `/api/health` e `/api/version`, e
as rotas que precisam do banco respondem `503` com o código `database_unavailable`; uma
fila inalcançável tem o mesmo formato — as escritas continuam registrando seus eventos do
outbox e o relay do scheduler os entrega. E os lockouts de credencial — cinco tentativas falhas
por e-mail e IP travam o `POST /api/tokens` e, contado à parte, o `POST /login`
por um minuto — contam na memória deste processo, onde a referência conta no cache
dela: zeram ao reiniciar e não são compartilhados entre réplicas, embora as sessões
em si vivam no Redis.

```shell
cp .env.example .env   # DATABASE_URL e REDIS_URL batem com o compose.yaml
cargo run -- key:generate   # escreve um APP_KEY novo no .env
docker compose up -d   # PostgreSQL e Redis
cargo run -- migrate
cargo run -- db:seed   # usuários de demonstração, o admin test@example.com / password, e preços
cargo run              # http://127.0.0.1:8000/api/health e /docs (APP_ENV=local)
cargo run -- queue:work      # em outro terminal: o worker de jobs
cargo run -- schedule:work   # e o scheduler (relay a cada minuto, prune diário)
cargo test --workspace
```

As suítes de banco (contratos dos ports, outbox, inbox, unit of work, console, fila,
scheduler e os testes de feature HTTP) rodam contra um PostgreSQL descartável que cada
teste cria e apaga pelas migrations. Aponte `TEST_DATABASE_URL` para um banco cujo usuário
possa criar bancos ao lado dele, e `TEST_REDIS_URL` para um Redis que as suítes
de fila, sessão e CSRF possam usar, e elas rodam de verdade; sem eles, imprimem
que estão pulando e passam:

```shell
TEST_DATABASE_URL=postgres://postgres@localhost/postgres \
TEST_REDIS_URL=redis://127.0.0.1:6379 cargo test --workspace
```

O `cleanstack new <nome> --framework axum` escreve um projeto a partir desta referência,
pelo `cli/templates/axum/template.manifest`, do mesmo jeito que a referência Laravel for
Rust alimenta o `cleanstack new`: a fundação mais o núcleo `identity`, sua infraestrutura
SeaORM, suas migrations, sua borda HTTP (usuários, tokens, versão, health, docs), seu
console, fila, scheduler e seeders, os arquivos de contêiner, e o glossário e o mapa de
contextos que os geradores mantêm em dia, sem o exemplo `sales`. Um projeto Axum
full-stack parte da mesma fundação só-API até a fase 3 trazer as páginas; os geradores
`/api` funcionam nos dois.
