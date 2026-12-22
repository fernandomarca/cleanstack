# axum-inertia — Inertia, páginas e CSRF Sanctum no Axum (ADR 0008, fase 3, fatia 3)
Issue: fatia 3 da fase 3 (sem issue no rastreador) | Data: 2026-12-21 | Branch: feat/axum-inertia
PR 1: #15 muse/axum-inertia → feat/axum-inertia, mergeado por Fernando em 21/12/2026 com merge commit daeb15e (sem squash). PR final: feat/axum-inertia → develop.

## Arquivos criados
- `references/axum/src/http/inertia.rs` — adaptador do protocolo Inertia (HTML/JSON, versão, partial reloads, redirects 303)
- `references/axum/src/http/assets.rs` — serviço do build do frontend pelo Axum
- `references/axum/src/http/handlers/users.rs` — handlers web de usuários (páginas Inertia)
- `references/axum/src/http/handlers/welcome.rs` — página Welcome
- `references/axum/tests/inertia.rs` — testes de protocolo, shared props, erros e Sanctum (Red)
- `references/axum/package.json`, `package-lock.json`, `tsconfig.json`, `vite.config.ts` — frontend React/Vite/Tailwind da referência
- `references/axum/resources/css/app.css`, `resources/js/app.tsx` — entrada do frontend
- `references/axum/resources/js/pages/Welcome.tsx`, `Auth/Login.tsx`, `Users/Index.tsx`, `Users/Create.tsx`, `Users/Edit.tsx`, `Error.tsx`, `welcome/artwork.tsx` — páginas espelhando a referência Laravel-Rust

## Arquivos modificados
- `references/axum/src/http/actor.rs`, `handlers/mod.rs`, `handlers/sessions.rs`, `handlers/api/version.rs`, `middleware/csrf.rs`, `middleware/mod.rs`, `http/mod.rs`, `lib.rs`, `routes/api.rs`, `routes/web.rs` — integração Inertia, shared props/auth, erros web e CSRF Sanctum na /api
- `references/axum/tests/csrf.rs`, `tests/sessions.rs` — cobertura do Sanctum e do login/logout Inertia
- `references/axum/Dockerfile`, `.dockerignore`, `.gitignore`, `README.md`, `README.pt-BR.md` — build do frontend e docs da referência
- `cli/src/actions.rs`, `describe.rs`, `generate.rs`, `layout.rs`, `main.rs`, `mcp.rs`, `new.rs` — CLI ciente do frontend/full-stack Axum
- `cli/templates/axum/template.manifest`, `cli/templates/axum/project/README.md`, `README.pt-BR.md` — template manifest [web] e docs do projeto gerado
- `cli/tests/generate.rs`, `cli/tests/new.rs` — testes dos geradores/template
- `AGENTS.md`, `CHANGELOG.md`, `CHANGELOG.pt-BR.md`, `README.md`, `README.pt-BR.md` — docs bilíngues e changelog da fatia

Total do PR #15: 52 arquivos, +7.939/−169, 7 commits (Red + T1–T5 + fix do Reviewer), um commit por task.

## Decisões técnicas
- Contratos fixados no Red e mantidos: Inertia v3; versão por hash do manifest com 409 em versão divergente; partial reloads only/except; erros de validação web via redirect com prop `errors`, /api mantém 422; login/logout JSON 2xx para não-Inertia e redirect 303 para Inertia (decisão de Fernando no plano aprovado em 20/12/2026).
- CSRF estilo Sanctum (decisão de Fernando em 19/12/2026): mutações da /api autenticadas por cookie exigem token CSRF (419 em mismatch); bearer isento.
- SSR fora da fatia e Echo/realtime fora (fase 4), conforme plano aprovado.
- Geradores full-stack (`new` sem --api, `scaffold --inertia`) ficam para a fatia 4, separada.
- Adaptador de protocolo próprio no Axum, sem crate de Inertia, com testes de protocolo.

## Desvios do spec
- Semântica do `--api`: o backend das páginas vai nos dois stacks (full-stack e --api), só o frontend fica fora do --api. Coerente com sessões/CSRF, documentado e testado, mas desvia da letra do aceite da T5 — aguarda ratificação de Fernando.
- `favicon.ico` binário não entrou pelo conector (snapshot UTF-8): o manifest o referencia; precisa de commit manual de Fernando ou push futuro com binário.
- Job `axum-frontend` de CI ainda não existe: bloco YAML entregue a Fernando para aplicar em `.github/workflows/ci.yml` (o conector não tem permissão de workflows).
- Paridade baixa registrada: RedirectIfAuthenticated, intended-redirect e clearHistory no logout.

## Vereditos
- Red: RED CONCLUÍDO — 23 testes, 17 falhando pela razão certa, só arquivos de teste, 1 commit (f3610c7).
- Green: T1 protocolo (2aa7859), T2 shared props/auth/erros (655a3c8), T3 Sanctum (db49dcb), T4 frontend (1dc7409), T5 template/docs (81930d0) — um commit por task.
- QA: APROVADO — 223 testes na referência com PostgreSQL e Redis reais, 57 na CLI, e2e 4/4, frontend types/check/build verdes.
- Reviewer: REQUER CORREÇÃO (2 médios: open redirect via referer e escape da shell) → Green corrigiu em fix próprio (daa9ee0) → QA revalidou → Reviewer APROVADO.

## Análise de eficiência da sessão
- **Duração de codificação:** não medida com precisão (commits publicados via snapshot têm timestamps de publicação agrupados em 20/12/2026 16:50–16:53 UTC; a execução da fatia começou ~10:58 -03 de 20/12/2026 e o PR #15 foi aberto no mesmo dia)
- **Duração de sessão completa:** idem, não medida com precisão pelos timestamps publicados
- **Tempo de PR:** PR #15 criado em 20/12/2026 e mergeado por Fernando em 21/12/2026 (~21h, incluindo a noite e a revisão dele); PR final feat→develop aberto em 21/12/2026, merge pendente de Fernando
- **Ciclos de retrabalho:** 1 (QA: 0 | Reviewer: 1)
- **Causas identificadas:** open redirect via referer e escape da shell não cobertos no Red original; infra de teste (PostgreSQL/Redis) caiu duas vezes durante a execução e foi reprovisionada, sem perda de código
- **Melhorias propostas:** processo — incluir casos de segurança de redirect/escape no checklist do Red em fatias com superfície web; processo — provisionar PostgreSQL/Redis de forma mais resiliente antes de fatias longas

## Diagnóstico de tokens da sessão
| Etapa | tokens | tool calls |
|---|---|---|
| Red/Green/QA/Reviewer | não medido | não medido |

**Total medido:** não medido | **Não medido:** todas as etapas (o Muse não expõe tokens por subagente)
**Maior concentração:** não medido
**Custo do retrabalho:** não medido; 1 ciclo Reviewer → Green → QA → Reviewer
**Fontes estruturais de ineficiência:** reprovisionamento da infra de teste duas vezes na mesma fatia

## Calibração de estimativas
`calibrate-estimates.py --check` rodado em 21/12/2026: pede recalibração por não haver calibração registrada nem doc de planning localizado (exit 1) — mesmo resultado das fatias anteriores; sem histórico de estimativas para recalibrar, nada a atualizar.

## Pendências de Fernando
1. Ratificar a semântica do `--api` (backend das páginas nos dois stacks, só frontend fora).
2. Aplicar o bloco `axum-frontend` em `.github/workflows/ci.yml` (entregue no corpo do PR #15).
3. Incluir manualmente o `favicon.ico` binário referenciado pelo manifest.
4. Merge do PR final feat/axum-inertia → develop com merge commit, sem squash. Cleanup das branches depois do merge final, com confirmação.
