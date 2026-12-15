# ADR 0005 — Organizar o núcleo por contexto quando o projeto passar das camadas

- **Status:** proposta, em espera até um projeto precisar (veja "Quando retomar")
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

### Os layouts comparados

Com dois contextos, `billing` e `shipping`. 📦 é um crate e 📁, um módulo dentro de um:

**Camadas (hoje): um crate por camada**

```
shop/                          📦 a aplicação
└── core/
    ├── domain/                📦  ← sem o framework
    │   ├── billing/           📁
    │   ├── shipping/          📁
    │   └── shared/            📁
    ├── application/           📦  ← sem o framework
    │   ├── billing/           📁
    │   └── shipping/          📁
    └── infrastructure/        📦  ← usa o framework
        ├── billing/           📁
        ├── shipping/          📁
        └── outbox, inbox...   📁
```

**A: um crate por contexto**

```
shop/                          📦 a aplicação
├── contexts/
│   ├── billing/               📦  ← ele inteiro enxerga o framework
│   │   ├── domain/            📁
│   │   ├── application/       📁
│   │   └── infrastructure/    📁
│   └── shipping/              📦
│       └── (os mesmos 3)      📁📁📁
└── shared/                    📦📦📦
```

**B: dois crates por contexto**

```
shop/                          📦 a aplicação
├── contexts/
│   ├── billing/
│   │   ├── core/              📦  ← sem o framework
│   │   │   ├── domain/        📁
│   │   │   └── application/   📁
│   │   └── infrastructure/    📦  ← usa o framework
│   └── shipping/
│       └── (os mesmos 2)      📦📦
└── shared/                    📦📦📦
```

**C: um crate por camada e contexto**

```
shop/                          📦 a aplicação
├── contexts/
│   ├── billing/
│   │   ├── domain/            📦  ← sem o framework
│   │   ├── application/       📦  ← sem o framework
│   │   └── infrastructure/    📦  ← usa o framework
│   └── shipping/
│       └── (os mesmos 3)      📦📦📦
└── shared/                    📦📦📦
```

O compilador protege uma fronteira entre crates; uma fronteira entre módulos precisa de um teste:

| Fronteira | Camadas | A | B | C |
|---|---|---|---|---|
| O domínio não usa o framework | compilador | teste | compilador | compilador |
| O domínio não usa a aplicação | compilador | teste | teste | compilador |
| Um contexto não usa outro | teste | compilador | compilador | compilador |
| Crates com 7 contextos | 4 | 11 | 18 | 25 |

Um protótipo (2026-12-15) dividiu projetos de API gerados em cada layout; todos os testes levados
passaram, menos o do `tests/architecture.rs` que procura os contextos no lugar antigo. Testamos as três
fronteiras da B, onde o compilador recusou o framework e o outro contexto, e o domínio da A, que
conseguiu usar o framework; o resto da tabela decorre das dependências. Mediana de cinco
recompilações, em segundos, depois de mudar o domínio de um contexto, numa máquina de 16 threads:

| | Camadas | A | B | C |
|---|---|---|---|---|
| `cargo check`, 7 contextos | 2,7 | 1,5 | 1,5 | 1,6 |
| Compilar a aplicação, 7 contextos | 4,7 | 3,3 | 3,3 | 3,5 |
| Compilar os testes do núcleo, 7 contextos | 1,3 | 1,4 | 0,6 | 0,7 |
| `cargo check`, 21 contextos | 6,3 | 2,8 | 2,8 | 2,9 |
| Compilar a aplicação, 21 contextos | 10,3 | 5,9 | 6,0 | 6,3 |
| Compilar os testes do núcleo, 21 contextos | 3,3 | 1,5 | 0,6 | 0,6 |

Os layouts divididos compilam só os testes do contexto que mudou. Os 7 contextos somam 16 mil linhas
de núcleo, e os 21, 46 mil. O ganho cresce com o projeto, e com poucos contextos é de cerca de um
segundo. Ele tem um piso: o crate da aplicação depende de todos os contextos, então sempre recompila.

## Decisão

Quando um projeto passar do layout por camadas, organizar o núcleo com **um crate por camada em
cada contexto** (C), ou com dois crates por contexto (B), que as medidas favorecem: compila tão
rápido quanto, com um terço a menos de crates por contexto, e deixa uma fronteira para um teste. A
escolha entre as duas fica para quando isto for retomado; o que segue descreve a C, e a B só junta os
dois primeiros crates dela:

```
shared/kernel            DomainRule, RuleKind (hoje core/domain/src/shared)
shared/application       Actor, ApplicationError, portas (hoje core/application/src/{ports,...})
shared/infrastructure    outbox, inbox, unit of work (hoje core/infrastructure/src/{outbox,inbox,shared})
contexts/<contexto>/domain           crate <contexto>-domain
contexts/<contexto>/application      crate <contexto>-application
contexts/<contexto>/infrastructure   crate <contexto>-infrastructure
```

- O workspace lista `shared/*` e `contexts/*/*`, mas um contexto novo ainda edita o `Cargo.toml` da
  raiz: a aplicação depende dos crates dele, e o `[workspace.dependencies]` os nomeia.
- As duas fronteiras viram garantias do compilador: um contexto só alcança outro por uma
  dependência declarada, que o `tests/architecture.rs` passa a proibir.
- O registro do outbox e as chamadas de `discover` do framework (uma por crate de infraestrutura,
  o que o framework aceita) vão para o crate da aplicação, o único que conhece todos os contextos.
  O outbox, que hoje chama os contextos, passa a receber as rotas da aplicação.
- A CLI registra a escolha no `cleanstack.toml` (`structure = "contexts"`): `cleanstack new
  --structure contexts` para um projeto novo, e `cleanstack restructure --to contexts`, um codemod
  rodado uma vez numa árvore git limpa, para mover um projeto existente; cada gerador mantém a
  sintaxe e escreve nos lugares novos.

<!-- cleanstack:skip:start -->
Este repositório, a referência acadêmica, mantém o layout por camadas. A decisão é executada no
repositório `cleanstack`.
<!-- cleanstack:skip:end -->

### Quando retomar

Quando um projeto real tiver um destes: mais de uns dez contextos, times donos de contextos, ou um
contexto prestes a virar serviço. Até lá o layout por camadas continua, e o `tests/architecture.rs`
mantém os contextos separados; desde a 0.2.1 ele também enxerga imports agrupados.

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
- **Um crate por contexto, com as camadas como módulos (A):** o menor número de crates das três e o
  mesmo ganho ao compilar a aplicação. Mas o crate depende do framework por causa da infraestrutura,
  então o domínio também pode usá-lo: no protótipo, um domínio que abria uma transação de banco
  compilou. Troca a garantia do compilador entre camadas por uma entre contextos, e testar o domínio
  de um contexto compila também os adaptadores dele.
