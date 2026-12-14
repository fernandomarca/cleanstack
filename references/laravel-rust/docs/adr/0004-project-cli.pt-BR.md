# ADR 0004 — Uma CLI independente cria projetos e gera módulos nesta arquitetura

- **Status:** aceita
- **Data:** 2026-12-11
- 🇺🇸 [English version](0004-project-cli.md)
- Complementa a [ADR 0002](0002-ddd-tactical-patterns.pt-BR.md) e a [ADR 0003](0003-integration-between-contexts.pt-BR.md)

## Contexto

O `laravel make:module` criava o esqueleto de um agregado nas quatro camadas e provou seu valor,
mas, como comando da aplicação, tinha limites:

- Rodava dentro da aplicação, então a aplicação inteira compilava antes de qualquer arquivo ser
  escrito, e um projeto que não compilava não podia ganhar módulos.
- Ia junto no binário de produção.
- Achava onde inserir código procurando linhas do fonte; o rustfmt quebrou uma dessas linhas e o
  comando passou a falhar em qualquer projeto, sem ninguém perceber, porque o teste usava o layout
  antigo.
- O `laravel new` só cria projetos a partir do skeleton oficial; nada cria um projeto nesta
  arquitetura, então todo projeto novo começa copiando este repositório e apagando os exemplos.

O NestJS mostra a experiência que queremos: uma CLI que cria o projeto (`nest new`) e o faz
crescer uma peça por vez (`nest generate module|resource|...`).

## Decisão

1. **Uma CLI independente**, o crate `cli/` do repositório cleanstack, ao lado desta referência: **cleanstack** (crate e binário). O
   nome não começa com "Laravel", como pede a política de marca da Laravel ("Do NOT use 'Laravel'
   as the first word in your project name"); a descrição é "Clean Architecture & DDD for Laravel
   Rust". Ele também deixa espaço para outros frameworks (Axum, Actix): as camadas de domínio e de
   aplicação já não dependem de nenhum, e o `cleanstack.toml` de um projeto registra o framework em
   que ele foi construído (`laravel-rust`, o único até agora). Ela só edita arquivos e nunca
   depende de `laravel-rust`, o que o `tests/architecture.rs` verifica.
2. **Construída em cinco passos**, cada um utilizável sozinho:
   1. Tirar os geradores da aplicação: `cleanstack generate context` e `cleanstack generate aggregate`
      (apelido `g`), no lugar do `laravel make:module`.
   2. `cleanstack new <nome>`: um projeto com toda a fundação (shared kernel, portas, outbox, inbox,
      borda HTTP, testes de guarda, CI, Dockerfile, ADRs) e o contexto **`identity`** como módulo
      base, já que o `Actor` da borda HTTP e a autenticação dependem de usuários. Nenhum outro
      módulo.
   3. `cleanstack g use-case` e `cleanstack g resource` (handlers da API, rotas, OpenAPI e testes de feature;
      `--inertia` para as páginas).
   4. `cleanstack g event` (um evento de integração versionado e sua linha no catálogo) e
      `cleanstack g consumer <contexto> --on <evento>` (camada anticorrupção, job e inbox).
   5. Os geradores também atualizam o glossário e o mapa de contextos.
3. **Os geradores nunca editam código escrito por uma pessoa.** Eles criam arquivos, declaram um
   módulo junto das outras declarações (ou no fim do arquivo) e reescrevem dois **registros** que
   pertencem à CLI: `core/infrastructure/src/registry.rs` (qual contexto entrega qual mensagem do
   outbox, e quais contextos seguem eventos de outros) e `src/http/registry.rs` (as rotas e a parte
   do OpenAPI de cada recurso `/api`, e as rotas de cada unidade de páginas). O `cleanstack sync` os refaz a partir de nomes de arquivo
   reservados, como o Next.js: uma pasta de contexto com `delivery.rs` ou `consumers.rs`; e, em
   qualquer profundidade de `src/http/handlers/api/`, uma pasta com `routes.rs` (`pub fn routes`) e
   `openapi.rs` (`pub struct Api`), que forma uma **unidade**, com os outros nomes de arquivo
   livres. Uma unidade costuma ser um recurso (`api/billing/invoices/`, ou `api/invoices/` com
   `--flat`), ou um contexto inteiro que liga os próprios recursos (`api/billing/`); o `sync` não
   olha dentro de uma unidade. Criar, renomear ou apagar pastas à mão só pede um `cleanstack sync`.
   As páginas seguem a mesma regra em `src/http/handlers/web/`, onde uma unidade é uma pasta com
   `routes.rs`; o `src/routes/web.rs` chama `registry::web_routes` uma vez, dentro do grupo
   autenticado. Nenhum comentário é obrigatório num projeto.
   Um agregado publica pelo outbox por padrão (`--events outbox`) ou descarta seus eventos
   (`--events none`, o adaptador `DiscardEvents`) até alguém precisar deles.
4. **Seguro por padrão.** Um gerador planeja todas as mudanças antes de escrever; recusa
   sobrescrever, o `--dry-run` lista as mudanças sem escrever, e o rustfmt (e, nas páginas, o
   formatador Vite+ do próprio projeto, quando há `node_modules`) formata o que foi escrito.
   Perguntas só aparecem num terminal, para o que o comando não recebeu (o nome do projeto, os
   campos de um agregado): scripts nunca ficam esperando uma resposta.
5. **Testado de ponta a ponta.** Testes unitários rodam os geradores num fixture mínimo; um teste
   de ponta a ponta copia esta referência, roda os geradores e compila o resultado
   (`cargo test -- --ignored` em `cli/`, também na CI).
6. **Bibliotecas**, as mesmas do framework sempre que possível: `clap` (derive) para os comandos,
   `clap_complete` para o autocompletar do shell (`cleanstack completions <shell>`), `heck` para os nomes
   e `cliclack` para as perguntas. Os templates são arquivos simples com `{{placeholders}}`, e o
   template do projeto entra no binário pelo build script, então nem `minijinja` nem `include_dir`
   foram necessários.
7. **Versão do layout.** O `cleanstack.toml` de um projeto registra a CLI que o criou e o **layout** do
   código que a CLI gera, um número que cresce sempre que o código gerado passa a esperar algo que
   projetos mais antigos não têm. Os geradores recusam um projeto de layout mais antigo e indicam o
   `cleanstack upgrade`, que lista o que mudou e o que fazer à mão, refaz os registros e, com `--done`,
   registra o layout novo; um layout mais novo pede uma CLI mais nova.
8. **Uma única fonte para o template.** O `cleanstack new` copia esta referência: os arquivos listados
   em `cli/templates/laravel-rust/template.manifest` (uma lista de inclusão, então arquivos de exemplo novos ficam de fora
   sozinhos), sem as linhas entre os comentários marcadores de exclusão nos arquivos compartilhados,
   mais `cli/templates/laravel-rust/project/`. O build script da CLI monta o template dentro do binário e falha
   se o vocabulário do exemplo vazar; o `cleanstack new` depois atualiza offline as entradas do próprio
   projeto no `Cargo.lock` e formata o código. Um crate publicado não tem o repositório em volta,
   então leva o template montado em `cli/template.bundle`, escrito antes do empacotamento por
   `CLEANSTACK_BUNDLE=$PWD/cli/template.bundle cargo build -p cleanstack`; o `cargo install --git` compila a partir
   do repositório e dispensa o bundle.

9. **CRUD por padrão.** O `cleanstack g aggregate` dá ao agregado o CRUD inteiro (casos de uso de criar,
   consultar, listar, atualizar e remover, escritas conferidas contra o `expected_version`, um fake em
   memória compartilhado), e o `cleanstack g resource` a sua unidade `/api` (`index`, `store`, `show`,
   `update`, `destroy`). O `cleanstack g scaffold` roda os dois: a pilha inteira num comando.
10. **Eventos e consumidores.** O `cleanstack g event` acrescenta um evento de integração versionado no
    `integration.rs` do contexto (`--version 2` ao lado da `V1`). O
    `cleanstack g consumer <contexto> --on <contexto>.<evento>` escreve um arquivo em `consumers/` do contexto
    que reage: um tipo próprio para o payload (sem campos até você acrescentar os que lê, porque um
    campo que o payload não tem faz a entrega falhar) e um job rodado uma vez por mensagem pelo inbox,
    mais o teste dele. O `sync` escreve o `consumers/mod.rs`.
11. **Campos.** O `g aggregate` e o `g scaffold` recebem os campos do agregado como `nome:tipo`
    (`string`, `text`, `int`, `bool`, `date`, `uuid`; `?` para um opcional; um único `name:string`
    por padrão). Eles chegam a todas as camadas: um value object por campo `string` (de 1 a 255
    caracteres, sem espaços nas pontas, com seu código de regra), uma struct `<Agregado>Details` com
    que o agregado é criado e atualizado, comandos, saídas, modelo, migration, validação, OpenAPI e
    valores de exemplo em todos os testes. O `g resource` os lê de volta da struct `Details` quando
    não recebe nenhum.
12. **Páginas.** O `--inertia` no `g resource` ou no `g scaffold` acrescenta as páginas do recurso:
    uma unidade em `src/http/handlers/web/` (listar, criar, editar, apagar, reaproveitando os tipos
    de entrada da unidade `/api`), as páginas React em `resources/js/pages/<Contexto>/<Recurso>/` e o
    teste delas.
13. **A documentação acompanha o código (passo 5).** Os geradores acrescentam linhas ao glossário
    (uma seção por contexto, uma linha por agregado ou caso de uso) e ao mapa de contextos (uma linha
    por evento publicado, e cada consumidor ao lado do evento a que reage), nos dois idiomas,
    achando cada tabela pelo título; a pessoa descreve os termos nas palavras do negócio.

## Consequências

- O scaffolding é instantâneo e funciona num projeto que não compila; o binário da aplicação não
  o carrega mais.
- O `laravel make:module` deixa de existir: use `cleanstack g aggregate <agregado> --context <contexto>`.
- Um projeto gerado antes de uma mudança de layout precisa do `cleanstack upgrade` antes de gerar de novo.
- Os registros pertencem à CLI: editá-los à mão é desfeito pelo próximo `cleanstack sync`. A ordem deles
  é alfabética, e as rotas `/api` ficam junto dos handlers, e não em `src/routes/`.
- Este repositório continua sendo a referência legível; a CLI é o jeito de começar projetos novos
  na mesma arquitetura.

## Alternativas consideradas

- **Manter os geradores como comandos da aplicação:** lentos, impossíveis com o build quebrado e
  levados para produção.
- **Um pacote registrando comandos `make:*` na aplicação:** as mesmas desvantagens, e não cria
  projetos.
- **Contribuir os geradores para o framework:** opinativos demais para o skeleton oficial; vale
  discutir quando a CLI estiver estável.
- **Editar Rust com `syn`:** preciso, mas descarta comentários e formatação.
- **Comentários marcadores onde o código entra:** foi a primeira tentativa; um comentário apagado
  quebrava os geradores, e o usuário não deveria manter comentários para uma ferramenta funcionar.
