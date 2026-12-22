# axum-generators — Geradores full-stack, --inertia e --api estrito no Axum (ADR 0008, fase 3, fatia 4)
Issue: fatia 4 da fase 3 (sem issue no rastreador) | Data: 2026-12-22 | Branch: feat/axum-generators
PR 1: #18 muse/axum-generators → feat/axum-generators, mergeado por Fernando em 22/12/2026 com merge commit bda2779 (sem squash), CI verde nos 5 jobs. PR final: feat/axum-generators → develop.

## Arquivos criados
- `cli/templates/axum/web_handlers.stub`, `web_routes.stub`, `web_unit.stub`, `pages_test.stub` — stubs web do gerador `--inertia` (T1)
- `cli/templates/axum/api/actor.stub`, `console_unreachable.stub`, `env_redis.stub`, `fallback.stub` — stubs do modo `--api` estrito (T3)
- `references/axum/src/http/handlers/web/mod.rs`, `web/identity/mod.rs`, `web/identity/users/mod.rs`, `web/identity/users/routes.rs` — unidade web gerada na referência (T2)

## Arquivos modificados
- `cli/templates/core/page_create.stub`, `page_edit.stub`, `page_index.stub` — páginas React movidas de `templates/laravel-rust/` para `templates/core/`, compartilhadas entre frameworks (decisão aprovada no plano)
- `references/axum/src/http/handlers/web/identity/users/handlers.rs` — users da referência migrado de `handlers/users.rs` para a unidade `web/identity/users/` gerada (T2)
- `cli/src/actions.rs`, `describe.rs`, `generate.rs`, `layout.rs`, `main.rs`, `mcp.rs`, `new.rs`, `sync.rs` — gerador `--inertia` no Axum (sai a recusa), sync montando `web_routes`, `--api` estrito
- `cli/templates/axum/template.manifest`, `project/README.md`, `project/README.pt-BR.md` — manifest `[web]` completo com marcadores nos arquivos compartilhados; docs do projeto gerado
- `cli/tests/generate.rs`, `mcp.rs`, `new.rs` — testes dos geradores/template (Red)
- `references/axum/src/config.rs`, `console/mod.rs`, `http/actor.rs`, `http/errors.rs`, `http/guards.rs`, `http/handlers/mod.rs`, `http/handlers/sessions.rs`, `http/inertia.rs`, `http/middleware/mod.rs`, `http/mod.rs`, `http/registry.rs`, `http/validation.rs`, `lib.rs`, `main.rs`, `routes/api.rs`, `routes/mod.rs`, `routes/web.rs` — integração da unidade web, coerção de formulário só nas rotas web, `--api` sem sessões/páginas
- `references/axum/Cargo.toml`, `.env.example`, `README.md`, `README.pt-BR.md`, `migration/src/lib.rs`, `migration/src/m00010101_000000_create_users_table.rs`, `tests/console.rs`, `tests/support/mod.rs` — referência e docs nos dois modos
- `AGENTS.md`, `CHANGELOG.md`, `CHANGELOG.pt-BR.md`, `README.md`, `README.pt-BR.md` — textos de paridade full-stack, `--api` estrito e changelog bilíngue (T5)

Total do PR #18: 60 arquivos, +1.601/−290, 14 commits publicados (10 da fatia, um por task/etapa, + 4 deleções de publicação — ver Desvios).

## Decisões técnicas
- Semântica do `--api` igual à do Laravel-Rust (decisão de Fernando em 22/12/2026, sem ratificar o comportamento anterior do Axum): sem páginas, sem sessões, sem Node; `POST /login` responde 404 no modo api; `key:generate` e `APP_KEY` só no full-stack. Fecha a pendência deixada pela fatia Inertia.
- Stubs de página React compartilhados entre frameworks em `cli/templates/core/` (decisão aprovada no plano em 22/12/2026).
- Users da referência Axum migra para a unidade `web/identity/users/` gerada, em vez de registry nascer vazio (decisão aprovada no plano).
- Status da ADR 0008 atualizado de carona neste PR final, refletindo fases 1–3 entregues (decisão aprovada no plano); nenhum bloco novo de CI nesta fatia.
- Coerção de formulário (`ValidatedForm`) só nas rotas web; `/api` mantém JSON tipado (fix de regressão da T1).
- Redirect-back sem Referer generalizado por método/forma para qualquer recurso (fix do Reviewer), com caso inválido no `pages_test.stub`.
- `--api` estrito sem layout bump, decisão registrada no manifest.

## Desvios do spec
- Publicação via snapshot do conector GitHub: as 4 deleções (3 `page_*.stub` movidos para `templates/core/` na T1 e `handlers/users.rs` movido para a unidade web na T2) entraram como commits extras de deleção via `delete_file`, com a mesma mensagem da task correspondente. Conteúdo final idêntico ao da branch local.
- Findings Baixa/Info do Reviewer registrados sem correção nesta fatia: justificativa do layout bump, sync api silencioso, `ValidatedForm` morto no modo api, coerção só i64, duplicações.

## Vereditos
- Red: RED CONCLUÍDO — testes falhando pela razão certa (geradores `--inertia` no Axum, `--api` estrito, sync web), só arquivos de teste, 1 commit (eb2f70a).
- Green: T1 stubs web + gerador `--inertia` (fee39bd), T2 users na unidade web + `web_routes` (08c0173), fix `ValidatedForm` só web (f814521), T3 `--api` estrito (2ad2c38), T4 e2e dois modos (428d47f), T5 docs/changelog bilíngues (de57e17) — um commit por task.
- QA: primeiro GAP IDENTIFICADO (S) — README do `--api` mandava `key:generate`; PO confirmou S, ciclo Red (4bf70b5) → Green (ef38c78), QA revalidou APROVADO.
- Reviewer: primeiro REQUER CORREÇÃO (Média: redirect-back sem Referer só conhecia `/users`) → Green corrigiu em fix próprio (c9cc1f3) → QA revalidou → Reviewer APROVADO.
- Testes finais: referência Axum 228 passed com PostgreSQL e Redis reais, sem skips; CLI 62 passed, 7 ignored; projeto gerado full com `scaffold --inertia` verde; projeto gerado `--api` compila/passa sem login; e2e "keeps passing as it grows" nos modos full (com npm build/types) e api verdes; fmt/clippy limpos. CI do PR #18 verde nos 5 jobs.

## Análise de eficiência da sessão
- **Duração de codificação:** 1h04min (Red 14:49 UTC → T5 15:53 UTC, 22/12/2026, commits locais)
- **Duração de sessão completa:** 1h37min (primeiro ao último commit local, incl. ciclos de correção; publicação à parte — o primeiro push expirou aguardando aprovação do conector e foi refeito com autorização de Fernando, PR #18 aberto 17:58 UTC)
- **Tempo de PR:** PR #18 criado 17:58 UTC e mergeado por Fernando 18:15 UTC (~17min, CI verde nos 5 jobs); PR final feat→develop aberto em 22/12/2026, merge pendente de Fernando
- **Ciclos de retrabalho:** 2 (QA: 1 | Reviewer: 1)
- **Causas identificadas:** textos do modo `--api` não acompanharam o `--api` estrito (GAP do QA); redirect-back sem Referer implementado só para `/users`, sem generalizar (Reviewer); aprovação de escrita do conector expirada na primeira publicação, sem perda de código
- **Melhorias propostas:** processo — em fatia que muda semântica de modo, incluir no Red um caso sobre os textos/README do modo afetado; processo — generalizar por método/forma já no Green quando o handler é gerado para qualquer recurso

## Diagnóstico de tokens da sessão
| Etapa | tokens | tool calls |
|---|---|---|
| Red/Green/QA/PO/Reviewer | não medido | não medido |

**Total medido:** não medido | **Não medido:** todas as etapas (o Muse não expõe tokens por subagente)
**Maior concentração:** não medido
**Custo do retrabalho:** não medido; 2 ciclos (QA GAP S e Reviewer média)
**Fontes estruturais de ineficiência:** republicação após aprovação expirada do conector

## Calibração de estimativas
`calibrate-estimates.py --check` rodado em 22/12/2026: pede recalibração por não haver calibração registrada nem doc de planning localizado (exit 1) — mesmo resultado das fatias anteriores; sem histórico de estimativas para recalibrar, nada a atualizar.

## Pendências de Fernando
1. Merge do PR final feat/axum-generators → develop com merge commit, sem squash. Cleanup das branches depois do merge final, com confirmação.
2. Fase 4 da ADR 0008 (realtime/broadcasting, docs bilíngues, tabela de versões, release) é a próxima etapa do plano, ainda sem fatia aprovada.
