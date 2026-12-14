# Glossário (linguagem ubíqua)

🇺🇸 [English version](glossary.md)

Os termos abaixo significam exatamente isto no código, nos testes, na API e nas conversas. Quando um
termo mudar, mude aqui primeiro e depois no código. Os nomes no código ficam em inglês.

## Compartilhado

| Termo (código) | Significado | No código |
| --- | --- | --- |
| Actor (ator) | Quem executa um caso de uso: um usuário logado, com seu id e se é admin. | `application::Actor` |
| System actor (ator do sistema) | A própria aplicação, para trabalho que nenhuma pessoa iniciou (reagir a um evento). Tem permissão de admin. | `Actor::system()` |
| Domain rule (regra de domínio) | Regra de negócio garantida pelo domínio; quebrá-la gera um código estável, como `sales.order_not_draft`. | `domain::shared::DomainRule` |
| Version (versão) | Quantas vezes um agregado foi gravado. Uma escrita baseada em versão antiga é recusada (`409`, `conflict.stale_version`). | `Order::version()` |
| Outbox message (mensagem do outbox) | Evento de domínio gravado junto com a mudança que o causou e entregue após o commit. | tabela `outbox_messages` |
| Integration event (evento de integração) | Evento que outros contextos e sistemas podem consumir, identificado por tipo e versão; seu JSON é um contrato. | `outbox::IntegrationEvent`, `UserRemovedV1` |
| Set-aside message (mensagem posta de lado) | Mensagem do outbox que falhou `MAX_ATTEMPTS` vezes; espera o `outbox:retry`. | `failed_at` |
| Inbox | O registro de qual consumidor já processou qual mensagem, para ignorar reentregas. | `inbox::once`, tabela `inbox_messages` |
| Consumer (consumidor) | Código de um contexto que reage a um evento de outro, com tipos próprios (camada anticorrupção). | `sales/consumers.rs` |
| Correlation id (id de correlação) | O id da requisição que originou um trabalho, levado para jobs e mensagens do outbox. | `X-Request-Id`, `correlation_id` |

## Contexto identity

| Termo (código) | Significado | No código |
| --- | --- | --- |
| User (usuário) | Quem pode fazer login. Identificado por um UUIDv7 escolhido antes de gravar. | `domain::identity::User` |
| Role (papel) | `admin` (gerencia usuários, vê todos os pedidos) ou `member`. | `Role` |
| Registration (cadastro) | Um admin criando um usuário; envia e-mail de boas-vindas. | `RegisterUser`, `UserEvent::Registered` |
| Update (atualização) | Um admin mudando nome, e-mail ou papel de um usuário; nenhum admin tira o próprio papel de admin. | `UpdateUser`, `identity.cannot_demote_self` |
| Removal (remoção) | Um admin excluindo outro usuário; ninguém remove a si mesmo. | `RemoveUser`, `identity.cannot_remove_self` |

## Contexto sales

| Termo (código) | Significado | No código |
| --- | --- | --- |
| Customer (cliente) | O usuário dono do pedido. Sales conhece clientes só pelo id. | `CustomerId` |
| Order (pedido) | Pedido de compra de um cliente, numa única moeda. A raiz de agregado de sales. | `domain::sales::Order` |
| Order line (linha) | Um SKU, uma quantidade (1–999) e um preço unitário. Linhas com o mesmo SKU se somam. | `OrderLine` |
| SKU | Código do item: 1 a 32 letras maiúsculas, dígitos ou hífens. | `Sku` |
| Money (dinheiro) | Valor na menor unidade da moeda (centavos), para somas nunca arredondarem. | `Money` |
| Draft (rascunho) | Pedido ainda sendo preenchido; só rascunhos aceitam linhas. | `OrderStatus::Draft` |
| Placed (fechado) | Pedido confirmado pelo cliente; precisa de ao menos uma linha. | `OrderStatus::Placed` |
| Cancelled (cancelado) | Pedido retirado pelo cliente ou por um admin; estado final. | `OrderStatus::Cancelled` |
| Price list (lista de preços) | Quanto cada SKU custa em cada moeda. Sales define os preços; o cliente nunca os escolhe. | `PriceList`, tabela `prices` |
| Not for sale (fora de venda) | SKU sem preço na moeda do pedido; não pode ser pedido. | `sales.sku_not_for_sale` |
| Departed customer (cliente que saiu) | Cliente cuja conta foi removida; seus rascunhos são cancelados e os pedidos fechados, mantidos. | `CancelCustomerDrafts` |
