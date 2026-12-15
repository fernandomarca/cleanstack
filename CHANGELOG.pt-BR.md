# Histórico de versões

🇺🇸 [English version](CHANGELOG.md)

O que muda para quem usa a CLI `cleanstack`. Para atualizar, rode de novo o comando de instalação:

```shell
cargo install cleanstack
cleanstack --version
```

Para instalar uma versão específica, informe-a, como `--version 0.2.0`.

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
