# Glossary (ubiquitous language)

🇧🇷 [Versão em português](glossary.pt-BR.md)

The words below mean exactly this in code, tests, API and conversations. When a term changes,
change it here first, then in the code. Add a section for each bounded context you create.

## Shared

| Term | Meaning | In code |
| --- | --- | --- |
| Actor | Whoever runs a use case: a signed-in user, with their id and whether they are an admin. | `application::Actor` |
| System actor | The application itself, for work no person started (reacting to an event). Has admin rights. | `Actor::system()` |
| Domain rule | A business rule the domain enforces; breaking it yields a stable code such as `identity.cannot_remove_self`. | `domain::shared::DomainRule` |
| Version | How many times an aggregate was stored. A write based on an older version is refused (`409`, `conflict.stale_version`). | `version()` on aggregates |
| Outbox message | A domain event stored with the change that caused it, delivered after the commit. | `outbox_messages` table |
| Integration event | An event other contexts and systems may consume, identified by type and version; its JSON is a contract. | `outbox::IntegrationEvent`, `UserRemovedV1` |
| Set-aside message | An outbox message that failed `MAX_ATTEMPTS` times; it waits for `outbox:retry`. | `failed_at` |
| Inbox | The memory of which consumer already processed which message, so redeliveries are skipped. | `inbox::once`, `inbox_messages` table |
| Consumer | Code in one context that reacts to another context's event, through its own types (anticorruption layer). | `<context>/consumers.rs` |
| Correlation id | The id of the request that caused a piece of work, carried into jobs and outbox messages. | `X-Request-Id`, `correlation_id` |

## Identity context

| Term | Meaning | In code |
| --- | --- | --- |
| User | Someone who can sign in. Identified by a UUIDv7 chosen before storage. | `domain::identity::User` |
| Role | `admin` (manages users and may act on anything) or `member`. | `Role` |
| Registration | An admin creating a user; it sends a welcome email. | `RegisterUser`, `UserEvent::Registered` |
| Update | An admin changing a user's name, email or role; no admin takes away their own admin role. | `UpdateUser`, `identity.cannot_demote_self` |
| Removal | An admin deleting another user; nobody removes themselves. | `RemoveUser`, `identity.cannot_remove_self` |
