# ADR 0007 — Servir a CLI a agentes de código por MCP com `cleanstack mcp`

- **Status:** proposta
- **Data:** 2026-12-15
- 🇺🇸 [English version](0007-mcp-server.md)
- Parte da [ADR 0004](0004-project-cli.pt-BR.md) e da [ADR 0006](0006-api-only-projects.pt-BR.md)

## Contexto

Agentes de código com terminal, como o Claude Code, já conseguem usar a CLI: o `AGENTS.md` de cada
projeto lista os comandos, e o `--dry-run` mostra as mudanças antes. Faltam três coisas:

- **O que o projeto contém.** Nenhum comando lista os contextos, agregados e eventos, então o agente
  lê a árvore de código para descobrir.
- **Entrada e saída tipadas.** O agente monta a linha de comando a partir de um texto e lê o
  resultado de outro texto, escrito para pessoas.
- **Clientes sem terminal**, que não conseguem usar a CLI.

O Model Context Protocol (MCP) cobre as três: um servidor declara ferramentas com um JSON Schema, e o
cliente as chama. No transporte stdio, o cliente inicia o servidor como processo filho e troca
mensagens JSON pelo stdin e pelo stdout dele.

A CLI ainda não está pronta para isso: `plan.rs`, `new.rs` e `main.rs` imprimem no stdout, e os
processos `cargo` e `rustfmt` que eles iniciam herdam o stdin, o stdout ou os dois. Qualquer um
desses casos corromperia o protocolo.

Um protótipo com uma ferramenta, no `rmcp` 3.14 (o SDK oficial para Rust), respondeu ao handshake,
listou a ferramenta com o schema derivado dos tipos Rust e devolveu sucesso e erro estruturados.
Também mostrou o custo: as dependências da CLI iriam de 56 para cerca de 119 crates, a maior parte
por causa do `tokio` e do `schemars`.

## Decisão

`cleanstack mcp` roda um servidor MCP por stdio, no mesmo binário.

1. **A lógica para de imprimir.** Criar um projeto, gerar, sincronizar e atualizar devolvem um
   resultado: arquivos criados e alterados, avisos e próximos passos. A linha de comando o imprime
   como hoje; o servidor MCP o devolve como conteúdo estruturado. Os processos filhos não recebem
   stdin, e o stdout deles nunca chega ao do servidor.
2. **Ferramentas**, uma por tarefa:

   | Ferramenta | O que faz | Escreve |
   |---|---|---|
   | `describe_project` | stack, layout, contextos, agregados com seus campos, eventos publicados e quem os consome | não |
   | `new_project` | o `cleanstack new`, full stack ou só de API | sim |
   | `scaffold`, `aggregate`, `resource`, `context`, `use_case`, `event`, `consumer` | os geradores | sim |
   | `sync` | reescreve os registros | sim |
   | `upgrade_notes` | o que mudou desde o layout do projeto | não |

   Toda ferramenta que escreve num projeto aceita `dry_run`. As que só leem dizem isso nas anotações,
   então o cliente pode rodá-las sem perguntar.

   O `describe_project` lê o código como texto, então funciona num projeto que não compila. Um
   agregado é uma struct `X` ao lado do seu `XId`, o que também acha os escritos à mão (`User`). Sem
   uma struct `XDetails`, os `fields` vêm como `null` e o arquivo é indicado para leitura; arquivos do
   domínio sem agregado são listados à parte, então nada fica de fora em silêncio.
3. **As mesmas regras da linha de comando.** As ferramentas chamam as mesmas funções: nunca
   sobrescrevem um arquivo, recusam um layout antigo e recusam páginas num projeto só de API. Uma
   recusa é um erro da ferramenta, com a mensagem que uma pessoa leria. As chamadas rodam uma por vez.
4. **Qual projeto.** Cada ferramenta aceita um `root` opcional. Sem ele, o servidor usa o
   `CLAUDE_PROJECT_DIR`, que o Claude Code define, ou então o diretório em que roda, e sobe até o
   projeto como a linha de comando faz.
5. **Sem shell.** Migrations, testes, `npm` e `upgrade --done` não são ferramentas: os resultados os
   citam como próximos passos, e o agente os roda com as permissões dele.
6. **Registrado uma vez por computador**, não por projeto:
   `claude mcp add --scope user --transport stdio cleanstack -- cleanstack mcp`, ou o mesmo comando em
   outro cliente. É isso que permite a um agente criar um projeto numa pasta vazia, e vale para os
   projetos que já existem. O `cleanstack new` não cria `.mcp.json`; uma equipe que queira um registra
   com `--scope project`.
7. **Uma feature padrão do Cargo, `mcp`**, guarda o servidor e as dependências dele:
   `cargo install --no-default-features` compila a CLI sem eles.
8. **Testado pelo protocolo.** Um teste inicia o `cleanstack mcp`, faz o handshake, lista as
   ferramentas, gera código na fixture e confere que os arquivos são iguais aos da linha de comando e
   que o stdout só traz mensagens do protocolo.

## Consequências

- O agente descobre o que o projeto contém numa chamada só, e não tem como errar o nome de uma flag.
- Separar a lógica da impressão também facilita mudar os geradores para a
  [ADR 0005](0005-core-per-context.pt-BR.md).
- A compilação padrão tem cerca do dobro das dependências e demora mais para instalar.
- Toda opção nova de um gerador precisa chegar à linha de comando e à ferramenta; um teste compara as
  duas listas.
- O `describe_project` segue convenções de nome: um agregado sem o `XId` no mesmo arquivo só aparece
  como um arquivo a ler.
- Registradas para o computador todo, as ferramentas também aparecem em projetos que o cleanstack não
  criou, onde respondem que não há um projeto cleanstack e não mudam nada.
- Nada muda no código gerado, então o `layout` não sobe.

## Alternativas consideradas

- **Só documentação (`AGENTS.md` ou uma skill):** não custa nada e continua valendo para agentes com
  terminal, mas não dá o conteúdo do projeto nem resultados tipados.
- **Um `.mcp.json` em todo projeto novo:** quem clona não precisa registrar nada, mas ele só existe
  depois do projeto, então nenhum agente conseguiria criar um, e é um arquivo a mais para quem não usa
  agentes.
- **Uma flag `--json` em cada comando:** saída tipada sem dependências novas, mas sem descoberta e sem
  clientes sem terminal. Fica fácil de acrescentar depois do passo 1, se alguém pedir.
- **Um crate separado, `cleanstack-mcp`:** mantém a CLI pequena, mas cria uma segunda instalação e duas
  versões que podem discordar sobre o layout que geram.
- **Implementar o protocolo à mão:** são poucas mensagens e nenhuma dependência, mas acompanharíamos
  sozinhos as revisões da especificação.
- **Um servidor HTTP remoto:** as ferramentas editam arquivos locais, então ele precisaria de acesso a
  eles.
