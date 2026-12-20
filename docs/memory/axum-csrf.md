# axum-csrf — CSRF nas rotas web/sessão do Axum (ADR 0008, fase 3, fatia 2)
Issue: fatia de plano (sem issue no rastreador) | Data: 2026-12-20 | Branch: feat/axum-csrf

Primeiro teste do porte completo do dev-flow-kit: dois PRs por issue
(`muse/axum-csrf` → `feat/axum-csrf` → `develop`), empilhado no PR #11
(sessões). A `develop` foi criada a partir da `main` em 2026-12-19.

## Arquivos criados
- `references/axum/src/http/csrf.rs` — emissão/rotação do token, cookie `XSRF-TOKEN`, comparação em tempo constante
- `references/axum/src/http/middleware/csrf.rs` — middleware de verificação nas rotas web (419 `csrf_token_mismatch`)
- `references/axum/tests/csrf.rs` — 17 testes da fatia (Red)

## Arquivos modificados
- `references/axum/src/http/handlers/sessions.rs` — `GET /login` emite o token; login rotaciona; logout limpa/invalida
- `references/axum/src/routes/web.rs` — middleware CSRF nas rotas web; `/api` fora
- `references/axum/src/config.rs`, `src/http/errors.rs`, `src/http/sessions.rs`, `src/http/mod.rs`, `src/http/middleware/mod.rs`, `src/lib.rs` — fiação e erro 419
- `references/axum/tests/sessions.rs`, `tests/support/mod.rs` — suporte de teste com token
- `cli/templates/axum/template.manifest` — `tests/csrf.rs` no projeto gerado
- `AGENTS.md`, `references/axum/README.md`, `README.pt-BR.md`, `CHANGELOG.md`, `CHANGELOG.pt-BR.md` — docs bilíngues

## Decisões técnicas
- Contrato fixado pelo Red: `GET /login` (seguro) abre/reusa a sessão guest e emite `XSRF-TOKEN` legível por JS, token guardado server-side; login rotaciona (guest morre); logout flush + cookie limpo/expirado.
- Métodos não-seguros nas rotas web exigem `X-XSRF-TOKEN` ou `X-CSRF-TOKEN` igual ao token da sessão; ausente/divergente/sem sessão → `419` sem executar o handler. Seguros isentos; `/api` fora do middleware.
- Os `503` (sem banco / sem `APP_KEY` fora de local/testing) precedem o 419.
- **Decisão de Fernando (2026-12-19): estilo Sanctum para a fatia Inertia** — exigir CSRF também nas mutações da `/api` quando a autenticação for por cookie, isentando bearer token.

## Desvios do spec
- Nenhum desvio de contrato. Desvio de processo: a fatia nasceu empilhada no PR #11 (que mirava a `main`) com destino final `develop` (criada sem sessões); resolvido pela opção A — #11 mergeado na `main` com merge commit (sem squash, preservando ancestralidade), PR de sincronização `main` → `develop` (#13) antes do PR final, que assim leva só o CSRF.

## Vereditos (dev-flow-kit)
- Red: RED CONCLUÍDO — 17 testes falhando pela razão certa, só arquivos de teste, 1 commit.
- Green: 3 tasks, um commit por task (emissão/rotação; middleware; template/docs) — disciplina que falhou no piloto, cumprida aqui.
- QA: APROVADO — referência Axum 184 passed com PostgreSQL+Redis reais (csrf 17/17, sessions 14/14), CLI 56 passed, e2e Axum verde, projeto gerado com csrf 17 + sessions 14, fmt/clippy limpos.
- Reviewer: APROVADO, sem bloqueantes. Findings registrados: cookie autenticando `/api` sem CSRF (decisão Sanctum acima), `XSRF-TOKEN` sem Max-Age, `GET /login` exigindo banco, acoplamento do 503 no middleware, comentário obsoleto no logout, flooding de sessões guest, token cru no cookie.

## Análise de eficiência da sessão
- **Duração de codificação:** commits publicados em 2026-12-19 (Red → último Green/docs); tempos de parede por papel não medidos nesta sessão.
- **Duração de sessão completa:** 2026-12-19, do Red ao PR #12 aberto no mesmo dia.
- **Tempo de PR:** PR 1 (#12, `muse/*`→`feat/*`): aberto 2026-12-19, mergeado por Fernando em 2026-12-20. PR final (`feat/*`→`develop`): aberto após este end-issue, merge pendente. PR #11 (sessões, base do empilhamento): mergeado na `main` em 2026-12-20, merge commit.
- **Ciclos de retrabalho:** 0 (QA: 0 | Reviewer: 0)
- **Causas identificadas:** restart do serviço derrubou PostgreSQL/Redis no meio da Task 2 (infra reprovisionada, implementação preservada no worktree); bancos scratch vazados de testes que paniquearam encheram o /tmp uma vez (limpeza via SQL).
- **Melhorias propostas:** processo — regra de empilhamento de branches quando a fatia-base mira outra branch que o destino final (caso #11/#12); processo — limpeza automática de bancos scratch de teste.

## Diagnóstico de tokens da sessão
| Etapa | tokens | tool calls |
|---|---|---|
| Red/Green/QA/Reviewer | não medido | não medido |

**Total medido:** não medido | **Não medido:** todas as etapas
**Maior concentração:** não medido
**Custo do retrabalho:** 0 ciclos de retrabalho
**Fontes estruturais de ineficiência:** nenhuma observada além das interrupções de infra acima.

Calibração de estimativas: `calibrate-estimates.js --check` executado em 2026-12-20 — pediu recalibração por não haver calibração registrada nem doc de planning localizado no projeto; sem histórico suficiente, nada a recalibrar ainda.
