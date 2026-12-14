# Context map (mapa de contextos)

🇺🇸 [English version](context-map.md)

```mermaid
flowchart LR
    subgraph Identity["identity (upstream)"]
        U[User · Role]
    end
    subgraph Sales["sales (downstream)"]
        O[Order · OrderLine · Money]
    end
    subgraph Shared["shared kernel"]
        R[DomainRule · RuleKind]
    end
    U -- "id do Actor → CustomerId (por valor)" --> O
    U -- "identity.user_removed v1 (outbox → ACL → CancelCustomerDrafts)" --> O
    Identity -. usa .-> Shared
    Sales -. usa .-> Shared
    Sales -- "eventos sales.order_* (outbox)" --> Out((outros sistemas))
    Identity -- "eventos identity.user_* (outbox)" --> Out
```

| Relação | Como |
| --- | --- |
| identity → sales | **Cliente/fornecedor por valor.** Sales recebe o id do usuário logado pelo `Actor` e o guarda como seu próprio `CustomerId`. Nunca importa `domain::identity`, e identity não sabe nada de pedidos. |
| Shared kernel | Só `domain::shared` (`DomainRule`, `RuleKind`): o contrato de erro que todo contexto segue. Mantenha-o mínimo. |
| identity → sales (eventos) | **Linguagem publicada + camada anticorrupção.** Identity publica `identity.user_removed` v1; sales o lê em `sales/consumers.rs` com um tipo próprio (`CustomerLeft`) e cancela os rascunhos do cliente pelo `CancelCustomerDrafts`, uma vez por mensagem (inbox). Veja a [ADR 0003](adr/0003-integration-between-contexts.pt-BR.md). |
| Integração | Os contextos publicam eventos versionados pelo outbox (`<contexto>.<evento>`, `event_version`); outros contextos ou sistemas reagem a esses eventos, nunca às tabelas ou entidades uns dos outros. |

Regras garantidas por `tests/architecture.rs`:

- Um contexto nunca importa outro (em `domain`, `application` e `infrastructure`).
- `domain` e `application` nunca dependem do framework, nem indiretamente.

## Eventos publicados

Cada um é um tipo em `infrastructure::<contexto>::integration`. Uma versão só muda de forma
compatível (campos opcionais novos); fora isso, publique a próxima versão ao lado dela.

| Evento | Versão | Payload | Reações |
| --- | --- | --- | --- |
| `identity.user_registered` | 1 | `user_id`, `by` | broadcast e e-mail de boas-vindas (identity) |
| `identity.user_updated` | 1 | `user_id`, `by` | broadcast (identity) |
| `identity.user_removed` | 1 | `user_id`, `by` | broadcast (identity); cancela os rascunhos do cliente (consumidor de sales) |
| `sales.order_drafted` | 1 | `order_id`, `customer_id` | — |
| `sales.order_placed` | 1 | `order_id`, `customer_id`, `total_minor`, `currency` | broadcast ao cliente (sales) |
| `sales.order_cancelled` | 1 | `order_id`, `customer_id` | broadcast ao cliente (sales) |

Um contexto novo ganha um módulo em cada crate; `cleanstack g context <contexto>` (ou `cleanstack g aggregate <agregado> --context <contexto>`) cria o esqueleto.
