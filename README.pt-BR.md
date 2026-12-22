# cleanstack

🇺🇸 [English version](README.md)

Clean Architecture e DDD para frameworks web em Rust: uma CLI que cria projetos e os faz crescer um
bounded context por vez, e as aplicações de referência de onde ela aprende. Começa pelo
[Laravel for Rust](https://laravel.com/rust/docs/0.x) por padrão, ou em
[Axum](https://docs.rs/axum) com `--framework axum` (ADR 0008: o mesmo núcleo e contrato
`/api`, infraestrutura SeaORM, login por sessão, CSRF, páginas Inertia e seus geradores, com o `--api` estritamente só-API lá também); outros frameworks (Actix) podem
vir depois.

O cleanstack não é afiliado à Laravel nem endossado por ela.

```
cli/                       a CLI cleanstack (crate e binário `cleanstack`)
references/laravel-rust/   a aplicação de referência para o Laravel for Rust, e o template dos projetos novos
references/axum/           a aplicação de referência para Axum (ADR 0008), idem
```

As camadas de domínio e de aplicação de toda referência nunca dependem de um framework; só a
infraestrutura e a borda HTTP dependem. É isso que permite uma CLI servir vários frameworks: em
`cli/templates/`, o `core/` guarda o que todo framework compartilha e o `laravel-rust/` o que é
específico dele.

## Começando

### Requisitos

- Rust 1.99 ou mais novo
- Docker (cada projeto traz um `compose.yaml`), ou seus próprios PostgreSQL e Redis
- Node.js 24 e npm, só para projetos full stack
- Opcional: o [Laravel CLI](https://laravel.com/rust/docs/installation). Sem ele, troque
  `laravel <comando>` por `cargo run -- <comando>`, e `laravel dev` por `npm run dev`.

### Instalar a CLI

```shell
cargo install cleanstack
```

Rode de novo para atualizar; o [histórico de versões](CHANGELOG.pt-BR.md) diz o que cada uma traz. A
partir de um clone deste repositório, use `cargo install --path cli`.

### Versões dos frameworks

O cleanstack tem numeração própria: ela acompanha as mudanças da CLI, não as de um framework. Esta é a
versão do framework em que os projetos novos começam:

| cleanstack | Laravel for Rust (`laravel-rust`) |
|---|---|
| 0.3.0 | 0.4 |
| 0.1.0 a 0.2.1 | 0.3 |

Atualizar a CLI não altera os projetos que você já tem, e os geradores continuam funcionando nos que
estão no `laravel-rust` 0.3. Para levar um deles à 0.4, siga os passos do
[histórico de versões](CHANGELOG.pt-BR.md#como-levar-um-projeto-ao-laravel-rust-040).

### Um projeto full stack

Páginas em Inertia + React, login por sessão e as rotas `/api`:

```shell
cleanstack new loja && cd loja
docker compose up -d        # PostgreSQL na 5432, Redis na 6379
laravel key:generate        # cria o .env com um APP_KEY novo
npm install                 # antes dos geradores: eles formatam as páginas com o formatador do projeto

cleanstack g scaffold invoice -c billing number total:int 'due_on:date?' --inertia

laravel migrate
laravel db:seed             # membros de exemplo e o admin test@example.com / password
laravel dev                 # servidor web, worker da fila e Vite
```

Entre em <http://localhost:8000/login> com `test@example.com` / `password` e abra
<http://localhost:8000/invoices>.

### Um projeto só de API

Sem páginas, login por sessão nem Node ([ADR 0006](references/laravel-rust/docs/adr/0006-api-only-projects.pt-BR.md)):

```shell
cleanstack new loja-api --api && cd loja-api
docker compose up -d
laravel key:generate

cleanstack g scaffold invoice -c billing number total:int 'due_on:date?'

laravel migrate
laravel db:seed
cargo run                   # o servidor web; rode `cargo run -- queue:work` em outro terminal
```

Em outro terminal, gere um token para o admin do seed e chame a API com ele:

```shell
laravel user:token test@example.com
curl http://localhost:8000/api/invoices -H "Authorization: Bearer <token>"
```

A documentação da API fica em <http://localhost:8000/docs> enquanto `APP_ENV=local`.

### Comandos

| Comando | O que faz |
|---|---|
| `cleanstack new <nome> [--api]` | Cria um projeto com a fundação e o contexto `identity`; `.` como nome usa o diretório atual, se estiver vazio |
| `cleanstack g scaffold <agregado> [campos] -c <contexto> [--inertia]` | O CRUD inteiro, do domínio até `/api`, e as páginas com `--inertia` |
| `cleanstack g aggregate <agregado> [campos] -c <contexto>` | Só o núcleo: domínio, casos de uso, adaptadores e migration |
| `cleanstack g resource <agregado> -c <contexto> [--inertia]` | As rotas `/api` de um agregado que já existe |
| `cleanstack g context <contexto>` | Um bounded context ainda sem agregados |
| `cleanstack g use-case <ação> -c <contexto> [--query]` | Um esqueleto de caso de uso |
| `cleanstack g event <evento> -c <contexto> [--version N]` | Um evento de integração versionado |
| `cleanstack g consumer <contexto> --on <contexto>.<evento>` | A reação de um contexto ao evento de outro |
| `cleanstack sync` | Reescreve os registros depois que você cria, renomeia ou apaga arquivos à mão |
| `cleanstack upgrade [--done]` | O que mudou desde o layout do projeto |
| `cleanstack mcp` | Oferece estes comandos a agentes de código (veja abaixo) |
| `cleanstack completions <shell>` | O script de autocompletar para bash, zsh, fish, elvish ou powershell |

Os campos são `nome:tipo`: `string` (o padrão), `text`, `int`, `bool`, `date` ou `uuid`, e `?` para um
opcional, entre aspas porque alguns shells expandem o caractere. Acrescente `--dry-run` a um gerador
para listar as mudanças sem escrever, e `--help` a qualquer comando para ver as opções.

### Agentes de código

O `cleanstack mcp` dá aos agentes os comandos acima como ferramentas [MCP](https://modelcontextprotocol.io),
mais a `describe_project`, que lista os contextos, agregados e eventos de um projeto
([ADR 0007](references/laravel-rust/docs/adr/0007-mcp-server.pt-BR.md)). Registre uma vez, para todos
os projetos do seu computador; no Claude Code:

```shell
claude mcp add --scope user --transport stdio cleanstack -- cleanstack mcp
```

Em outros clientes, registre um servidor stdio com o comando `cleanstack` e o argumento `mcp`. Depois
peça, por exemplo, "crie um projeto loja com o cleanstack e adicione uma invoice com number e total em
billing". As ferramentas só editam arquivos: migrations e testes o agente roda com as permissões dele.

Para instalar a CLI sem o servidor e as dependências dele, acrescente `--no-default-features` ao
`cargo install`.

### Saiba mais

O [README](references/laravel-rust/README.pt-BR.md) da referência explica a arquitetura, e as
[ADRs](references/laravel-rust/docs/adr) as decisões por trás dela; a
[ADR 0004](references/laravel-rust/docs/adr/0004-project-cli.pt-BR.md) descreve a CLI.

## Desenvolvimento

```shell
cd references/laravel-rust && cargo test --workspace      # a referência (precisa de PostgreSQL)
cd references/axum && cargo test --workspace              # a referência Axum (PostgreSQL e Redis)
cd references/axum && npm ci && npm run build             # o frontend dela, servido de public/build
cd cli && cargo test                                        # a CLI contra fixtures
cd cli && cargo test -- --ignored                           # ponta a ponta: projeto novo e geradores
```

A CLI monta os templates dos projetos a partir das referências quando é compilada,
então uma mudança na referência e nos geradores entra no mesmo commit, e os testes de ponta a ponta
conferem os dois juntos.

## Origem

O cleanstack nasceu do [laravel-rust-clean](https://github.com/fernandomarca/laravel-rust-clean),
uma referência acadêmica que fica congelada na tag `v0.1.0-academic`.

## Licença

MIT, veja [LICENSE.md](LICENSE.md).
