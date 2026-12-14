# ADR 0002 — Padrões táticos de DDD: contextos, identidade, concorrência, outbox, atores e códigos de erro

- **Status:** aceita
- **Data:** 2026-12-10
- 🇺🇸 [English version](0002-ddd-tactical-patterns.md)
- Complementa a [ADR 0001](0001-clean-architecture-core.pt-BR.md)

## Contexto

A ADR 0001 separou o core do framework, mas o único exemplo (usuários) tinha regras triviais e
deixava lacunas: identidade atribuída pelo banco, nenhuma atualização, eventos entregues só em
memória, autorização fora dos casos de uso e erros sem código estável.

## Decisão

1. **Bounded contexts.** Cada crate tem um módulo por contexto (`identity`, `sales`), mais
   `domain::shared` como shared kernel mínimo. Contextos nunca importam uns aos outros; sales se
   refere a clientes só pelo id. Veja o [context map](../context-map.pt-BR.md).
2. **Identidade escolhida antes de gravar.** Agregados recebem um UUIDv7 da porta `IdGenerator`,
   então nascem completos. Usuários passaram de id inteiro para UUIDv7.
3. **Um agregado de verdade.** `Order` é dono das suas `OrderLine`s e mantém seus invariantes
   (moeda única, 1 a 20 linhas, SKUs somados, `Draft → Placed | Cancelled`). Valores são `Money` em
   centavos.
4. **Concorrência otimista.** Agregados têm `version`; repositórios gravam com `WHERE version = ?`
   e falham com `ApplicationError::Conflict` (`409`). O cliente também pode mandar
   `expected_version` para recusar uma mudança baseada no que viu por último.
5. **Outbox transacional.** Os publicadores gravam os eventos em `outbox_messages` dentro da
   transação do caso de uso; o `RelayOutbox` (em fila, despachado no commit) os entrega com
   `SKIP LOCKED`, e o `outbox:relay` roda a cada minuto para recuperar sobras. As mensagens levam o
   id de correlação da requisição.
6. **Autorização nos casos de uso.** Todo caso de uso recebe um `Actor`; as permissões são decididas
   na camada de aplicação, igual para web, API, console e jobs. O agregado de outra pessoa aparece
   como não encontrado.
7. **Códigos de erro estáveis.** Erros de domínio implementam `DomainRule` (`code`, `kind`); a borda
   HTTP traduz o tipo em `422` (com o campo), `403` ou `409`, e o JSON traz o `code`.
8. **Portas para tempo e ids.** `Clock` e `IdGenerator` deixam os casos de uso determinísticos nos testes.
9. **Testes de proteção mais fortes.** Os testes de arquitetura leem o `cargo metadata`
   (dependências transitivas) e checam o isolamento entre contextos; testes de propriedade
   (`proptest`) cobrem os value objects.
10. **Gerador.** `laravel make:module <agregado> --context <contexto>` gera as quatro camadas, para
    módulos novos seguirem estas decisões por padrão.

## Consequências

- Mais código por módulo do que a ADR 0001 mediu, em troca de regras que se mantêm sob
  concorrência e eventos que nunca se perdem nem saem para mudanças desfeitas.
- A entrega é "pelo menos uma vez": se o processo cair entre entregar e marcar como publicado, um
  consumidor pode receber a mesma mensagem duas vezes; consumidores precisam ser idempotentes.
- O `expected_version` é opcional; clientes que não o mandam continuam protegidos contra gravações
  concorrentes.
- A tabela do outbox cresce; apague periodicamente as mensagens já publicadas.

## Alternativas consideradas

- **Sequências do banco para ids:** mais simples, mas o agregado fica incompleto até ser gravado.
- **Lock pessimista:** bloqueia leituras e exige manter locks entre requisições.
- **Despachar eventos direto após o commit:** perde eventos se o processo parar no meio.
