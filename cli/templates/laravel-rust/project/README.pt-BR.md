# {{project}}

🇺🇸 [English version](README.md)

Uma aplicação [Laravel for Rust](https://laravel.com/rust/docs) cujas regras de negócio vivem num
núcleo de Clean Architecture e DDD (`core/`), criada com `cleanstack new` a partir da referência
{{reference}}. Começa com a fundação e um bounded context, `identity`
(usuários, papéis, login); acrescente seus contextos um de cada vez.

Leia [`docs/adr/`](docs/adr) para as decisões por trás do layout, [`docs/context-map.pt-BR.md`](docs/context-map.pt-BR.md)
e [`docs/glossary.pt-BR.md`](docs/glossary.pt-BR.md) para o seu domínio, e o [`AGENTS.md`](AGENTS.md) para as convenções.

## Primeiros passos

<!-- cleanstack:web:start api=readme-pt-BR/requirements -->
Requisitos: Rust 1.99+, Node.js 22+, Docker (ou seus próprios PostgreSQL e Redis) e, opcionalmente,
<!-- cleanstack:web:end -->
a [CLI do Laravel](https://laravel.com/rust/docs/installation) (sem ela, use `cargo run -- <comando>`).

```shell
docker compose up -d        # PostgreSQL na 5432, Redis na 6379
laravel key:generate        # cria o .env a partir do .env.example com um APP_KEY novo
<!-- cleanstack:web:start -->
npm install
<!-- cleanstack:web:end -->
laravel migrate
laravel db:seed             # membros de exemplo, mais o admin test@example.com / password
<!-- cleanstack:web:start api=readme-pt-BR/run -->
laravel dev                 # servidor web, worker da fila e Vite
<!-- cleanstack:web:end -->
```

<!-- cleanstack:web:start api=readme-pt-BR/open -->
Abra <http://localhost:8000/login> e entre com `test@example.com` / `password`. Rode
`laravel schedule:work` em outro terminal para reenviar mensagens do outbox que ficaram para trás.
<!-- cleanstack:web:end -->

> A senha do seed e as credenciais do `compose.yaml` são só para desenvolvimento local.

## Fazendo a aplicação crescer

A CLI [cleanstack](https://crates.io/crates/cleanstack) gera o código. Instale uma vez por
computador:

```shell
cargo install cleanstack
```

Depois, dentro do projeto:

```shell
cleanstack g scaffold invoice -c billing number total:int 'due_on:date?'  # o CRUD inteiro, do domínio até /api/invoices
<!-- cleanstack:web:start -->
cleanstack g scaffold invoice -c billing number --inertia  # e também as páginas: listar, criar, editar, apagar
<!-- cleanstack:web:end -->
cleanstack g scaffold invoice -c billing --dry-run  # mostra as mudanças sem escrever
cleanstack g aggregate invoice -c billing number    # só o núcleo; depois `cleanstack g resource invoice -c billing`
cleanstack g context shipping                       # um bounded context em cada crate do núcleo
cleanstack g use-case approve_invoice -c billing    # esqueleto de caso de uso (`--query` para leitura)
cleanstack g event invoice_paid -c billing          # um evento de integração versionado
cleanstack g consumer shipping --on billing.invoice_paid  # shipping reage a ele, uma vez por mensagem
cleanstack upgrade                                  # o que mudou desde o layout deste projeto (cleanstack.toml)
```

Agentes de código podem usar os mesmos comandos como ferramentas MCP; no Claude Code, registre com
`claude mcp add --scope user --transport stdio cleanstack -- cleanstack mcp`.

Os campos são `nome:tipo`: `string` (o padrão), `text`, `int`, `bool`, `date` ou `uuid`, e `?` para
um opcional.

Os nomes gerados (`create_invoice`, `delete_invoice`...) são provisórios: renomeie-os com os verbos
do seu contexto quando o modelo ganhar linguagem própria, como o `identity` faz com `register_user` e
`remove_user`. Depois rode `laravel migrate`, crie um contrato para o novo repositório e descreva os
termos e eventos novos nas linhas que os geradores acrescentaram ao glossário e ao mapa de contextos.
Os geradores nunca editam o código que você escreveu; depois de criar, renomear ou apagar arquivos à
mão, rode `cleanstack sync` para refazer os dois registros da CLI (`core/infrastructure/src/registry.rs` e
`src/http/registry.rs`).

## Testes

```shell
cargo test -p domain -p application   # o núcleo: milissegundos, sem banco
cargo test --workspace                # tudo (precisa do PostgreSQL)
cargo clippy --workspace --all-targets -- -D warnings
<!-- cleanstack:web:start -->
npm run types:check && npm run check
<!-- cleanstack:web:end -->
```

## Antes de ir para produção

- Troque todas as credenciais de desenvolvimento (`compose.yaml`, usuários do seed); mantenha segredos fora do repositório.
- Sirva por HTTPS e restrinja o CORS em `src/config/cors.rs`.
- `laravel reverb:start` é servidor de desenvolvimento: aponte as `REVERB_*` para um serviço WebSocket
  compatível com o protocolo Pusher, ou defina `BROADCAST_CONNECTION=log`.
- Crie alerta para mensagens do outbox postas de lado (`outbox_messages.failed_at IS NOT NULL`); o
  `laravel outbox:retry` as envia de novo.
- Gere a imagem com `docker build .` e rode um container por processo: servidor web (sem comando),
  `queue:work` e `schedule:work`, mais `migrate --force` uma vez por deploy.
