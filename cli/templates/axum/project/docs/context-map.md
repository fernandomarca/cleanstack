# Context map

🇧🇷 [Versão em português](context-map.pt-BR.md)

```mermaid
flowchart LR
    subgraph Identity["identity"]
        U[User · Role]
    end
    subgraph Shared["shared kernel"]
        R[DomainRule · RuleKind]
    end
    Identity -. uses .-> Shared
    Identity -- "identity.user_* events (outbox)" --> Out((other systems))
```

| Relationship | How |
| --- | --- |
| Shared kernel | Only `domain::shared` (`DomainRule`, `RuleKind`): the error contract every context honours. Keep it tiny. |
| Integration | Contexts publish versioned events through the outbox (`<context>.<event>`, `event_version`); other contexts react in their `consumers/` folder, never to each other's tables or entities. |

Rules, enforced by `tests/architecture.rs`:

- A context never imports another context (`domain`, `application` and `infrastructure` alike).
- `domain` and `application` never depend on the framework, not even transitively.

## Published events

Each is a type in `infrastructure::<context>::integration`. Change a version only compatibly (add
optional fields); otherwise publish the next version beside it.

| Event | Version | Payload | Reactions |
| --- | --- | --- | --- |
| `identity.user_registered` | 1 | `user_id`, `by` | audit listener and welcome email (identity) |
| `identity.user_updated` | 1 | `user_id`, `by` | audit listener (identity) |
| `identity.user_removed` | 1 | `user_id`, `by` | audit listener (identity) |

A new context gets its own module in each crate: `cleanstack g context <context>`.
