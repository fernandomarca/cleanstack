# {{project}}

🇺🇸 [English version](README.md)

Um projeto cleanstack em Axum, criado com `cleanstack new {{project}} --framework axum`
([ADR 0008](https://github.com/fernandomarca/cleanstack/blob/main/references/laravel-rust/docs/adr/0008-axum-framework.pt-BR.md)).
Ele tem o contexto `identity` sobre HTTP — usuários em `/api/users`, tokens bearer
emitidos e revogados em `/api/tokens`, `/api/version`, `/api/health`, OpenAPI 3.1 com
Swagger UI em `/docs` enquanto `APP_ENV=local`, login e logout por sessão em `/login` e
`/logout` (sessões no servidor em Redis, CSRF nas rotas web e, no estilo Sanctum, nas
mutações `/api` autenticadas por cookie; tokens bearer são isentos) e as páginas Inertia
(`Welcome` em `/`, `Auth/Login`, as telas de `Users`, `Error`) com seu frontend React +
TypeScript + Tailwind em `resources/js`, construído pelo Vite para `public/build` e
servido pela própria borda Axum — sobre o mesmo núcleo que um projeto Laravel for Rust
recebe: `core/domain` e `core/application`, sua infraestrutura SeaORM em
`core/infrastructure` (a unit of work ambiente, o outbox transacional, o inbox
idempotente), migrations em Rust na crate `migration` e a borda HTTP em `src/http/`, com a
raiz de composição em `src/use_cases/`. Um binário roda todos os processos, com os nomes de
comando da referência: `cargo run -- key:generate` (só full-stack: escreve um
`APP_KEY` novo no `.env`), `migrate`, `db:seed`, `user:token <email>`, `outbox:relay`,
`outbox:retry`, `outbox:prune`, `queue:work` (jobs tipados no apalis com
Redis: o relay do outbox, o e-mail de boas-vindas por lettre ou pelo driver de log, os
listeners de auditoria) e `schedule:work` (relay a cada minuto, prune diário). Cresça
o projeto com os geradores — `cleanstack g context <contexto>`,
`cleanstack g scaffold <agregado> -c <contexto>`, `g aggregate`, `g resource`,
`g use-case`, `g event`, `g consumer` e `cleanstack sync` — que escrevem o mesmo
núcleo que um projeto Laravel for Rust recebe, com adaptadores SeaORM, uma migration
na crate `migration` e uma unidade `/api` por recurso; eles mantêm
`docs/glossary.pt-BR.md` e `docs/context-map.pt-BR.md` (e as versões em inglês) em
dia. Gerar páginas também funciona: o `cleanstack g scaffold <agregado> -c <contexto>
--inertia` (e o `g resource --inertia`) também escreve uma unidade `web/` com os
handlers e rotas das páginas, as páginas React (Index, Create, Edit) e o teste delas, e
o `cleanstack sync` registra a unidade no `web_routes`. Um projeto criado com `--api`,
em vez disso, é estritamente só-API: nada da metade web acima — sem páginas, login por
sessão, CSRF nem Inertia, sem `package.json`, `resources/` nem toolchain Node, o
`POST /login` respondendo `404`, o `Dockerfile` construindo sem o estágio de frontend —
e o `--inertia` é recusado nele.

O broadcasting realtime é o protocolo WebSocket da própria aplicação — sem
Pusher/Reverb e sem servidor realtime separado. O `BROADCAST_CONNECTION=log`,
o padrão no `.env.example`, o mantém desligado (publicar só registra no log, os
upgrades WebSocket respondem `503` `broadcast_unavailable`); o
`BROADCAST_CONNECTION=redis` o liga sobre Redis pub/sub no `REDIS_URL`, e o
`compose.yaml` passa isso ao app, ao lado do Redis dele. Todo projeto serve
`/api/broadcasting/ws`, autenticado só por token bearer, onde o cliente assina
no próprio socket autenticado —
`{"type":"subscribe","channel":"private-users"}` — e recebe os eventos de
identidade (`UserCreated`, `UserUpdated`, `UserRemoved`, só ids) que a entrega
do outbox publica, em qualquer processo que rode o relay. Um projeto full-stack
também serve `/broadcasting/ws`, autenticado só pelo cookie de sessão e
exigindo um `Origin` same-origin no handshake (um de outra origem ou
ausente responde `403` `origin_forbidden`, para outro site não usar o
cookie de sessão), e o cliente do frontend dele (`resources/js/realtime.ts`, sem dependência nova)
assina a página `Users` por ele enquanto o broadcasting está ligado.

```shell
cp .env.example .env   # DATABASE_URL e REDIS_URL batem com o compose.yaml
cargo run -- key:generate   # só full-stack: escreve um APP_KEY novo no .env
docker compose up -d   # PostgreSQL e Redis
cargo run -- migrate && cargo run -- db:seed
npm install && npm run build   # só full-stack: o frontend, servido de public/build
cargo run              # http://127.0.0.1:8000, /api/health e /docs (npm run dev para HMR do Vite)
cargo run -- queue:work      # em outro terminal
cargo run -- schedule:work   # e o scheduler
cargo test --workspace
```

O admin semeado é `test@example.com` / `password`, só para desenvolvimento local; troque
todas as credenciais de desenvolvimento (`compose.yaml`, usuários semeados) antes de
publicar, e mantenha segredos fora do repositório. O `Dockerfile` constrói uma imagem —
assets do frontend incluídos, sem processo Node em produção — cujo comando escolhe o
processo: nenhum para o servidor web, `queue:work`, `schedule:work` e `migrate --force`
uma vez por deploy.

Sem `DATABASE_URL`, a aplicação continua respondendo health e versão; as rotas que
precisam do banco respondem `503` com o código `database_unavailable`, e uma fila
inalcançável deixa os eventos do outbox para o relay do scheduler. O lockout de tokens
(cinco tentativas falhas por e-mail e IP travam o `POST /api/tokens` por um minuto) conta
na memória deste processo: ele zera ao reiniciar e não é compartilhado entre réplicas.

As suítes de banco rodam contra um PostgreSQL descartável que cada teste cria e apaga
pelas migrations quando `TEST_DATABASE_URL` aponta para um banco cujo usuário pode criar
bancos ao lado dele, e as suítes de fila, sessão, CSRF, Inertia e broadcasting contra um Redis quando
`TEST_REDIS_URL` está definida; sem elas, imprimem que estão pulando e passam. O
`npm run types:check` e o `npm run check` cobrem o frontend (projetos full-stack).
