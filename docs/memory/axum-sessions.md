# axum-sessions — Sessões e login no Axum (ADR 0008, fase 3, fatia 1)

Fatia: piloto da skill dev-flow-kit no Muse | Data: 2026-12-18 | Branch: `muse/axum-sessions` | PR único para `main`

## O que foi feito

- `POST /login` e `POST /logout` JSON na referência Axum: sessão no servidor (tower-sessions, store Redis próprio sobre o cliente já usado pela fila), cookie assinado com `APP_KEY` (HttpOnly, SameSite=Lax, Secure fora de local/testing, expiração por inatividade de 120 min), `cycle_id` no login contra fixação, logout com flush server-side.
- Actor a partir da sessão com a mesma semântica do bearer (id + is_admin, autorização nos use cases); bearer presente decide sozinho.
- Login verifica Argon2id contra o hash; senha em texto puro no banco nunca autentica; email desconhecido recebe 422 idêntico com hash dummy para timing; rate limit 5 falhas/min por email+IP, sucesso limpa.
- Comando `key:generate`: escreve `APP_KEY` (64 chars) no `.env` preservando o resto, arquivo novo `0600`, chave nunca impressa. Sem `APP_KEY` (ou com menos de 32 chars) fora de local/testing, endpoints de sessão respondem `503 app_key_unavailable`.
- Template da CLI acompanha: manifest inclui os arquivos novos e `tests/sessions.rs`; `cleanstack new --framework axum` sugere `key:generate`. Docs/changelog bilíngues atualizados.

## Fluxo (dev-flow-kit)

- Red `9b320a5`: 20 testes falhando pela razão certa, só arquivos de teste.
- Green `7480705` (tasks 1–3) e `40dae25` (task 4).
- QA APROVADO: referência Axum 163 passed com PostgreSQL+Redis reais, CLI 56 passed, e2e do projeto gerado verde.
- Reviewer REQUER CORREÇÃO (2 médias): `tests/sessions.rs` fora do manifest; `APP_KEY` curta aceita em produção. Green `02dd394` corrigiu; QA revalidou (164 passed, e2e com sessions 14/14 no projeto gerado); Reviewer APROVADO.
- Baixas registradas para fatias futuras: crescimento do mapa de lockout, logout exigindo banco, duplicação do fluxo de credencial login/tokens, CSRF como pré-requisito da fatia Inertia, cobertura de flags de cookie.

## Análise de eficiência da sessão

- Ciclos de retrabalho: 1 (correções médias do Reviewer), sem GAP de QA.
- Interrupções de infraestrutura: provedor de inferência sobrecarregado derrubou 3 tentativas de spawn do Green task 4 (sem tocar arquivos); verificação de risco pausou o QA até a aprovação explícita de Fernando ser citada no brief.
- Tokens por papel: não medido.
- Calibração de estimativas: `--check` pede recalibração (sem linha de calibração registrada); fica para quando houver histórico de issues neste formato.
