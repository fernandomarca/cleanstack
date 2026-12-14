# ADR 0005 — Organizar o núcleo por contexto quando o projeto passar das camadas

- **Status:** proposta (adiada para o repositório `cleanstack`)
- **Data:** 2026-12-13
- 🇺🇸 [English version](0005-core-per-context.md)
- Parte da [ADR 0001](0001-clean-architecture-core.pt-BR.md) e da [ADR 0004](0004-project-cli.pt-BR.md)

## Contexto

O núcleo tem um crate por camada (`core/domain`, `core/application`, `core/infrastructure`), cada um
com um módulo por bounded context. O Cargo garante as camadas: o `domain` não consegue importar o
framework porque não depende dele. Os contextos só ficam separados por um teste
(`tests/architecture.rs`): o compilador deixaria `billing` importar `identity`. Mudar um contexto
recompila todos os contextos dos crates que a mudança toca.

Com dois contextos, esse é o jeito mais claro de ensinar as camadas. Deixa de bastar quando o
projeto tem muitos contextos, times donos deles ou contextos que podem virar serviços próprios.

## Decisão

Quando um projeto passar do layout por camadas, organizar o núcleo com **um crate por camada em
cada contexto**:

```
shared/kernel            DomainRule, RuleKind (hoje core/domain/src/shared)
shared/application       Actor, ApplicationError, portas (hoje core/application/src/{ports,...})
shared/infrastructure    outbox, inbox, unit of work (hoje core/infrastructure/src/{outbox,inbox,shared})
contexts/<contexto>/domain           crate <contexto>-domain
contexts/<contexto>/application      crate <contexto>-application
contexts/<contexto>/infrastructure   crate <contexto>-infrastructure
```

- O workspace lista `shared/*` e `contexts/*/*`, então um contexto novo não exige editá-lo.
- As duas fronteiras viram garantias do compilador: um contexto só alcança outro por uma
  dependência declarada, que o `tests/architecture.rs` passa a proibir.
- O registro do outbox e as chamadas de `discover` do framework (uma por crate de infraestrutura,
  o que o framework aceita) vão para o crate da aplicação, o único que conhece todos os contextos.
- A CLI registra a escolha no `cleanstack.toml` (`structure = "contexts"`): `cleanstack new
  --structure contexts` para um projeto novo, e `cleanstack restructure --to contexts`, um codemod
  rodado uma vez numa árvore git limpa, para mover um projeto existente; cada gerador mantém a
  sintaxe e escreve nos lugares novos.

<!-- cleanstack:skip:start -->
Este repositório, a referência acadêmica, mantém o layout por camadas. A decisão é executada no
repositório `cleanstack`.
<!-- cleanstack:skip:end -->

## Consequências

- Mudar um contexto recompila só os crates dele e a aplicação.
- O topo da árvore mostra o negócio (`billing`, `shipping`), e apagar ou extrair um contexto é
  mover uma pasta.
- O projeto tem 3 crates por contexto mais 3 compartilhados: 18 crates com 5 contextos, cada um com
  seu `Cargo.toml`. Os crates compartilhados precisam continuar pequenos.
- Os templates da CLI precisam de um caminho por estrutura, e os testes de ponta a ponta rodam uma
  vez por estrutura.
- O `restructure` reescreve imports em código escrito por pessoas, o que a CLI nunca faz fora dele;
  é um passo explícito e reversível, e o `cargo check` depois dele diz se algo escapou.

## Alternativas consideradas

- **Manter o layout por camadas:** certo para poucos contextos e para ensinar; a fronteira entre
  contextos continua sendo um teste.
- **Um crate por contexto, com as camadas como módulos:** o Rust não restringe dependência entre
  módulos, então o domínio poderia usar o framework; troca a garantia mais importante do núcleo por
  uma mais fraca.
