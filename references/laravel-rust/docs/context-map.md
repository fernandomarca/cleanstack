# Context map

🇧🇷 [Versão em português](context-map.pt-BR.md)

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
    U -- "Actor id → CustomerId (by value)" --> O
    U -- "identity.user_removed v1 (outbox → ACL → CancelCustomerDrafts)" --> O
    Identity -. uses .-> Shared
    Sales -. uses .-> Shared
    Sales -- "sales.order_* events (outbox)" --> Out((other systems))
    Identity -- "identity.user_* events (outbox)" --> Out
```

| Relationship | How |
| --- | --- |
| identity → sales | **Customer/supplier by value.** Sales receives the signed-in user's id through the `Actor` and stores it as its own `CustomerId`. It never imports `domain::identity`, and identity knows nothing about orders. |
| Shared kernel | Only `domain::shared` (`DomainRule`, `RuleKind`): the error contract every context honours. Keep it tiny. |
| identity → sales (events) | **Published language + anticorruption layer.** Identity publishes `identity.user_removed` v1; sales reads it in `sales/consumers.rs` with its own type (`CustomerLeft`) and cancels that customer's drafts through `CancelCustomerDrafts`, once per message (inbox). See [ADR 0003](adr/0003-integration-between-contexts.md). |
| Integration | Contexts publish versioned events through the outbox (`<context>.<event>`, `event_version`); other contexts or systems react to those events, never to each other's tables or entities. |

Rules, enforced by `tests/architecture.rs`:

- A context never imports another context (`domain`, `application` and `infrastructure` alike).
- `domain` and `application` never depend on the framework, not even transitively.

## Published events

Each is a type in `infrastructure::<context>::integration`. Change a version only compatibly (add
optional fields); otherwise publish the next version beside it.

| Event | Version | Payload | Reactions |
| --- | --- | --- | --- |
| `identity.user_registered` | 1 | `user_id`, `by` | broadcast and welcome email (identity) |
| `identity.user_updated` | 1 | `user_id`, `by` | broadcast (identity) |
| `identity.user_removed` | 1 | `user_id`, `by` | broadcast (identity); cancel the customer's drafts (sales consumer) |
| `sales.order_drafted` | 1 | `order_id`, `customer_id` | — |
| `sales.order_placed` | 1 | `order_id`, `customer_id`, `total_minor`, `currency` | broadcast to the customer (sales) |
| `sales.order_cancelled` | 1 | `order_id`, `customer_id` | broadcast to the customer (sales) |

A new context gets its own module in each crate; `cleanstack g context <context>` (or `cleanstack g aggregate <aggregate> --context <context>`) scaffolds it.
