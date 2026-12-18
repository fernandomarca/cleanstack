# Context map (mapa de contextos)

🇺🇸 [English version](context-map.md)

```mermaid
flowchart LR
    subgraph Identity["identity"]
        U[User · Role]
    end
    subgraph Shared["shared kernel"]
        R[DomainRule · RuleKind]
    end
    Identity -. usa .-> Shared
    Identity -- "eventos identity.user_* (outbox)" --> Out((outros sistemas))
```

| Relação | Como |
| --- | --- |
| Shared kernel | Só `domain::shared` (`DomainRule`, `RuleKind`): o contrato de erro que todo contexto segue. Mantenha-o mínimo. |
| Integração | Os contextos publicam eventos versionados pelo outbox (`<contexto>.<evento>`, `event_version`); outros contextos reagem na sua pasta `consumers/`, nunca às tabelas ou entidades uns dos outros. |

Regras garantidas por `tests/architecture.rs`:

- Um contexto nunca importa outro (em `domain`, `application` e `infrastructure`).
- `domain` e `application` nunca dependem do framework, nem indiretamente.

## Eventos publicados

Cada um é um tipo em `infrastructure::<contexto>::integration`. Uma versão só muda de forma
compatível (campos opcionais novos); fora isso, publique a próxima versão ao lado dela.

| Evento | Versão | Payload | Reações |
| --- | --- | --- | --- |
| `identity.user_registered` | 1 | `user_id`, `by` | listener de auditoria e e-mail de boas-vindas (identity) |
| `identity.user_updated` | 1 | `user_id`, `by` | listener de auditoria (identity) |
| `identity.user_removed` | 1 | `user_id`, `by` | listener de auditoria (identity) |

Um contexto novo ganha um módulo em cada crate: `cleanstack g context <contexto>`.
