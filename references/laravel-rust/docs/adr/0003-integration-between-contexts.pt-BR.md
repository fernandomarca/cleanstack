# ADR 0003 — Integrar contextos por eventos versionados, inbox e camada anticorrupção

- **Status:** aceita
- **Data:** 2026-12-11
- 🇺🇸 [English version](0003-integration-between-contexts.md)
- Complementa a [ADR 0002](0002-ddd-tactical-patterns.pt-BR.md)

## Contexto

A ADR 0002 gravava eventos num outbox, mas deixou quatro lacunas que uma referência precisa
fechar:

- Nenhum contexto reagia a outro: a integração por eventos era prometida, mas nunca mostrada.
- Os payloads eram `json!` montados na hora, sem versão: mudar um campo quebrava os leitores sem
  aviso.
- A entrega é "pelo menos uma vez", mas nenhum consumidor mostrava como ser idempotente; um
  `identity.user_registered` reentregue enviava o e-mail de boas-vindas duas vezes.
- Uma mensagem que sempre falhava era retentada a cada minuto, para sempre, e nada apagava as
  mensagens entregues. Além disso, o cliente escolhia o preço unitário das linhas do próprio pedido.

## Decisão

1. **Linguagem publicada.** Cada evento que outros contextos podem ler é um tipo em
   `infrastructure::<contexto>::integration`, com a versão no nome (`UserRemovedV1`), que
   implementa `outbox::IntegrationEvent` (`TYPE`, `VERSION`). O outbox grava `event_version`, e os
   leitores casam o par `(event_type, event_version)`. Uma versão só muda de forma compatível
   (campos opcionais novos); fora isso, publique a `V2` ao lado da `V1` e continue lendo as duas
   até não restar mensagem `V1`.
2. **Camada anticorrupção.** Um contexto segue os eventos de outro em `<contexto>/consumers.rs`:
   lê o payload com um tipo próprio e pequeno (`CustomerLeft`), pega só o que precisa e o
   transforma num comando seu. Nunca importa o contexto que publicou. O relay oferece cada
   mensagem aos assinantes depois que o contexto dono a entrega.
3. **Consumidores são jobs em fila atrás de um inbox.** O consumidor despacha um job por mensagem;
   o job roda o caso de uso dentro de `inbox::once(consumidor, message_id, ..)`, que reivindica
   `(consumidor, message_id)` em `inbox_messages` na mesma transação do trabalho. Uma mensagem
   repetida é ignorada; uma que falha desfaz a reivindicação e é retentada.
4. **O ator do sistema.** Trabalho que nenhuma pessoa iniciou roda como `Actor::system()`
   (permissão de admin, id nulo), para os casos de uso continuarem decidindo a autorização.
5. **Primeira reação: clientes que saíram.** Quando identity publica `identity.user_removed`,
   sales cancela os rascunhos desse cliente (`CancelCustomerDrafts`) e mantém os pedidos fechados.
6. **Retentativas limitadas e limpeza.** Cada mensagem é entregue no seu próprio savepoint, então
   uma falha também descarta o que ela já tinha despachado. Depois de `MAX_ATTEMPTS` (10) falhas, a
   mensagem recebe `failed_at` e espera o `outbox:retry`. O `outbox:prune` (diário, guarda 7 dias)
   apaga as mensagens entregues e as entradas antigas do inbox.
7. **O preço vem de sales.** `AddOrderLine` pede à porta `PriceList` o preço do SKU na moeda do
   pedido; um SKU sem preço é recusado com `sales.sku_not_for_sale` (`422`).
8. **Uma imagem para todos os processos.** O `Dockerfile` gera uma única imagem; o comando escolhe
   o servidor web, `queue:work`, `schedule:work` ou `migrate --force`.

## Consequências

- Uma reação nova é um braço no consumidor, um job e um caso de uso, tudo dentro do contexto que
  reage; quem publica não muda.
- Eventos são contrato: renomear um campo é quebra de compatibilidade pega na revisão, não em
  produção.
- Efeitos no banco acontecem exatamente uma vez por consumidor; efeitos fora dele (um e-mail) só se
  repetem se a transação falhar depois de o e-mail sair.
- A ordem das mensagens não é garantida entre retentativas; os consumidores precisam tolerar isso
  (os nossos não dependem de ordem).
- Mensagens postas de lado precisam de alguém: crie alerta para `failed_at IS NOT NULL`.
- `POST /api/orders/{order}/lines` não aceita mais `unit_price_minor` (quebra para clientes da API).

## Alternativas consideradas

- **Consumidor chamando código ou tabelas do outro contexto:** acopla os contextos e quebra os
  testes de arquitetura.
- **Tipos de evento no shared kernel:** todo contexto passaria a depender de todo evento; o kernel
  continua restrito a `DomainRule` e `RuleKind`.
- **Consumir dentro do relay:** um consumidor lento ou com falha travaria todos os outros.
- **Um broker de mensagens (Kafka, SQS, RabbitMQ):** vale entre serviços; dentro de um único
  deployable, o outbox no banco e a fila dão as mesmas garantias com menos para operar.
