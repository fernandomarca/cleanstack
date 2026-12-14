# Glossário (linguagem ubíqua)

🇺🇸 [English version](glossary.md)

Os termos abaixo significam exatamente isto no código, nos testes, na API e nas conversas. Quando um
termo mudar, mude aqui primeiro e depois no código. Os nomes no código ficam em inglês. Acrescente
uma seção para cada bounded context que você criar.

## Compartilhado

| Termo (código) | Significado | No código |
| --- | --- | --- |
| Actor (ator) | Quem executa um caso de uso: um usuário logado, com seu id e se é admin. | `application::Actor` |
| System actor (ator do sistema) | A própria aplicação, para trabalho que nenhuma pessoa iniciou (reagir a um evento). Tem permissão de admin. | `Actor::system()` |
| Domain rule (regra de domínio) | Regra de negócio garantida pelo domínio; quebrá-la gera um código estável, como `identity.cannot_remove_self`. | `domain::shared::DomainRule` |
| Version (versão) | Quantas vezes um agregado foi gravado. Uma escrita baseada em versão antiga é recusada (`409`, `conflict.stale_version`). | `version()` nos agregados |
| Outbox message (mensagem do outbox) | Evento de domínio gravado junto com a mudança que o causou e entregue após o commit. | tabela `outbox_messages` |
| Integration event (evento de integração) | Evento que outros contextos e sistemas podem consumir, identificado por tipo e versão; seu JSON é um contrato. | `outbox::IntegrationEvent`, `UserRemovedV1` |
| Set-aside message (mensagem posta de lado) | Mensagem do outbox que falhou `MAX_ATTEMPTS` vezes; espera o `outbox:retry`. | `failed_at` |
| Inbox | O registro de qual consumidor já processou qual mensagem, para ignorar reentregas. | `inbox::once`, tabela `inbox_messages` |
| Consumer (consumidor) | Código de um contexto que reage a um evento de outro, com tipos próprios (camada anticorrupção). | `<contexto>/consumers.rs` |
| Correlation id (id de correlação) | O id da requisição que originou um trabalho, levado para jobs e mensagens do outbox. | `X-Request-Id`, `correlation_id` |

## Contexto identity

| Termo (código) | Significado | No código |
| --- | --- | --- |
| User (usuário) | Quem pode fazer login. Identificado por um UUIDv7 escolhido antes de gravar. | `domain::identity::User` |
| Role (papel) | `admin` (gerencia usuários e pode agir sobre tudo) ou `member`. | `Role` |
| Registration (cadastro) | Um admin criando um usuário; envia e-mail de boas-vindas. | `RegisterUser`, `UserEvent::Registered` |
| Update (atualização) | Um admin mudando nome, e-mail ou papel de um usuário; nenhum admin tira o próprio papel de admin. | `UpdateUser`, `identity.cannot_demote_self` |
| Removal (remoção) | Um admin excluindo outro usuário; ninguém remove a si mesmo. | `RemoveUser`, `identity.cannot_remove_self` |
