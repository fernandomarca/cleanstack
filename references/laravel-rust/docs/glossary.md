# Glossary (ubiquitous language)

🇧🇷 [Versão em português](glossary.pt-BR.md)

The words below mean exactly this in code, tests, API and conversations. When a term changes,
change it here first, then in the code.

## Shared

| Term | Meaning | In code |
| --- | --- | --- |
| Actor | Whoever runs a use case: a signed-in user, with their id and whether they are an admin. | `application::Actor` |
| System actor | The application itself, for work no person started (reacting to an event). Has admin rights. | `Actor::system()` |
| Domain rule | A business rule the domain enforces; breaking it yields a stable code such as `sales.order_not_draft`. | `domain::shared::DomainRule` |
| Version | How many times an aggregate was stored. A write based on an older version is refused (`409`, `conflict.stale_version`). | `Order::version()` |
| Outbox message | A domain event stored with the change that caused it, delivered after the commit. | `outbox_messages` table |
| Integration event | An event other contexts and systems may consume, identified by type and version; its JSON is a contract. | `outbox::IntegrationEvent`, `UserRemovedV1` |
| Set-aside message | An outbox message that failed `MAX_ATTEMPTS` times; it waits for `outbox:retry`. | `failed_at` |
| Inbox | The memory of which consumer already processed which message, so redeliveries are skipped. | `inbox::once`, `inbox_messages` table |
| Consumer | Code in one context that reacts to another context's event, through its own types (anticorruption layer). | `sales/consumers.rs` |
| Correlation id | The id of the request that caused a piece of work, carried into jobs and outbox messages. | `X-Request-Id`, `correlation_id` |

## Identity context

| Term | Meaning | In code |
| --- | --- | --- |
| User | Someone who can sign in. Identified by a UUIDv7 chosen before storage. | `domain::identity::User` |
| Role | `admin` (manages users, sees every order) or `member`. | `Role` |
| Registration | An admin creating a user; it sends a welcome email. | `RegisterUser`, `UserEvent::Registered` |
| Update | An admin changing a user's name, email or role; no admin takes away their own admin role. | `UpdateUser`, `identity.cannot_demote_self` |
| Removal | An admin deleting another user; nobody removes themselves. | `RemoveUser`, `identity.cannot_remove_self` |

## Sales context

| Term | Meaning | In code |
| --- | --- | --- |
| Customer | The user who owns an order. Sales knows customers only by id. | `CustomerId` |
| Order | A customer's request to buy, in a single currency. The aggregate root of sales. | `domain::sales::Order` |
| Order line | A SKU, a quantity (1–999) and a unit price. Lines with the same SKU merge. | `OrderLine` |
| SKU | Stock keeping unit: 1–32 uppercase letters, digits or dashes. | `Sku` |
| Money | An amount in the currency's minor unit (cents), so sums never round. | `Money` |
| Draft | An order still being filled; only drafts accept lines. | `OrderStatus::Draft` |
| Placed | An order the customer committed to; it needs at least one line. | `OrderStatus::Placed` |
| Cancelled | An order withdrawn by its customer or an admin; final. | `OrderStatus::Cancelled` |
| Price list | What each SKU costs in each currency. Sales sets prices; customers never choose them. | `PriceList`, `prices` table |
| Not for sale | A SKU with no price in the order's currency; it cannot be ordered. | `sales.sku_not_for_sale` |
| Departed customer | A customer whose account was removed; their drafts are cancelled, their placed orders kept. | `CancelCustomerDrafts` |
