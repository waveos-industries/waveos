# Plano: Múltiplos Perfis, Extensões (`agent-plugin` / MCP / Skills) e Marketplace no WaveOS

Baseado na pesquisa [compozy-marketplace-e-premium.md](../../research/compozy-marketplace-e-premium.md).
Sem alterações de código neste documento; cada passo abaixo deve ser executado de forma incremental, validado e revisado antes de avançar ao próximo.

## Decisões arquiteturais aprovadas

1. **Runtime incremental:** Iniciar com `agent-plugin` (`skills` + `mcpServers`) e `extension.toml` enxuto conectados ao `wave-acp` (`session/new`), mantendo o modelo preparado para evoluir depois para subprocessos JSON-RPC 2.0 e Host API como no CompozyOS.
2. **Múltiplos perfis:** Introduzir `profiles` no `wave-core` (persistência SQLite + escopo `(profile_id, workspace_id)` para extensões, inputs, segredos por `secret_env` e overrides MCP).
3. **Modelo comercial:** Postergado para após testes e validação; nenhuma lógica de cobrança, licença ou paywall entra neste plano.

---

## Etapas de implementação (passos pequenos)

### Passo 1 — Domínio e persistência de Perfis (`wave-core`)
- **Arquivos:** `crates/wave-core/src/domain.rs`, `crates/wave-core/src/store.rs`, `crates/wave-core/src/config.rs`
- **Escopo:**
  - Modelar `Profile` (`id`, `name`, `is_default`, `created_at`, `updated_at`) e `ProfileScope` (`global` vs `profile_id` + `workspace_id`).
  - Criar tabela `profiles` no SQLite (`.waveos/state.db`), garantindo um perfil padrão (`default`) no boot/migração.
  - Operações CRUD no `Store`: listar, criar, renomear (com preparação/validação de conflito), definir ativo/padrão e excluir (bloqueando remoção do último perfil ou do padrão ativo).
- **Critério de aceite:** Testes unitários em `wave-core` cobrindo criação do perfil `default`, unicidade de nome, troca de perfil ativo e proteção contra remoção inválida.

### Passo 2 — API, CLI e UI básica de Perfis (`wave-daemon`, `wave-cli`, `web/src/`)
- **Arquivos:** `crates/wave-daemon/src/web/mod.rs`, `crates/wave-daemon/src/web/catalog.rs`, `crates/wave-cli/src/main.rs`, `web/src/app.tsx`, `web/src/api.ts`, `web/src/settings.tsx`
- **Escopo:**
  - Endpoints HTTP: `GET /api/profiles`, `POST /api/profiles`, `PUT /api/profiles/:id`, `POST /api/profiles/:id/activate`, `DELETE /api/profiles/:id`, incluindo `active_profile` no `GET /api/snapshot` e evento SSE em `/api/events`.
  - Subcomandos `wave profile {list, create, use, rename, delete}`.
  - Seletor de perfil ativo no shell (`web/src/app.tsx`) e gerenciamento em `Settings`.
- **Critério de aceite:** Testes `Router::oneshot` para todas as rotas de perfil, `cargo test`, typecheck TS e build do frontend passando.

### Passo 3 — Schema de Extensões e Parser `agent-plugin` / `extension.toml` (`wave-core`)
- **Arquivos:** `crates/wave-core/src/store.rs`, novo módulo `crates/wave-core/src/extensions/` (`mod.rs`, `manifest.rs`, `agent_plugin.rs`)
- **Escopo:**
  - Tabelas SQLite: `extensions`, `extension_installations` (`(extension_name, profile_id, workspace_id)` com `''` para global), `extension_profile_enablement`, `extension_inputs`, `extension_env_bindings` (`secret_ref` apenas, nunca valor em texto puro) e `extension_mcp_overrides`.
  - Leitor de manifesto `agent-plugin` (`plugin.json`, `.claude-plugin/plugin.json`, `.codex-plugin/plugin.json`, `.cursor-plugin/plugin.json`) extraindo `skills` (`SKILL.md`) e `mcpServers` (`stdio` / `http`), ignorando `commands`/`agents`/`hooks` com diagnósticos explícitos.
  - Leitor de `extension.toml` enxuto (metadados, `inputs`, `resources.skills`, `resources.mcp_servers`, `[gateway]` digest opcional).
  - Confinamento de paths (rejeitar path traversal fora da raiz da extensão).
- **Critério de aceite:** Testes com fixtures locais de `agent-plugin` e `extension.toml` validando parsing, diagnósticos de componentes ignorados e bloqueio de path traversal.

### Passo 4 — Injeção de MCP Servers e Skills no `wave-acp` e `Engine` (`wave-acp`, `wave-core`)
- **Arquivos:** `crates/wave-acp/src/lib.rs`, `crates/wave-core/src/engine.rs`
- **Escopo:**
  - Substituir `"mcpServers": []` hardcoded em `crates/wave-acp/src/lib.rs:266` por lista dinâmica de `McpServerConfig` passada no `RunRequest`.
  - No `Engine`, resolver extensões habilitadas para o `(profile_id, workspace_id)` da execução, montar `mcpServers` (resolvendo apenas nomes de variáveis de ambiente via `secret_env` / `env` sanitizado) e disponibilizar lista/resumo de `skills` ativas no contexto da tarefa.
- **Critério de aceite:** Teste de integração em `wave-acp` e `wave-core` comprovando que apenas MCPs habilitados no perfil ativo são enviados em `session/new`, sem vazar segredos em logs ou no banco.

### Passo 5 — Cache SHA-256, Trust Gate e Ciclo de Vida Transacional (`wave-core`, `wave-daemon`)
- **Arquivos:** `crates/wave-core/src/extensions/cache.rs`, `trust.rs`, `lifecycle.rs`, `crates/wave-daemon/src/web/extensions.rs`
- **Escopo:**
  - Cache content-addressed por SHA-256 com staging atômico e verificação de digest.
  - Trust Gate: tiers `official` / `community` vs `unverified` (bloqueado por padrão sem opt-in explícito no `waveos.toml` + requisição); confirmação de `gateway_requirement_digest`.
  - Ciclo de vida transacional com rollback de banco e disco: `preview-install`, `install`, `configure` (`inputs` / `secrets`), `enable/disable` por perfil, `update` (individual e lote), `reinstall` e `remove` (desanexar escopo vs remover pacote).
  - Rotas HTTP `/api/extensions*` protegidas por origin/header guard.
- **Critério de aceite:** Testes automatizados comprovando rejeição de digest inválido, bloqueio de `unverified`, exigência de `secret_env` para inputs `secret`, e rollback completo quando a ativação falha.

### Passo 6 — Serviço de Catálogo, Fontes v3 e Cache Offline (`wave-core`, `wave-daemon`)
- **Arquivos:** `crates/wave-core/src/marketplace/` (`mod.rs`, `source.rs`, `projection.rs`), `crates/wave-daemon/src/web/marketplace.rs`
- **Escopo:**
  - Tabelas `marketplace_catalog_entries`, `marketplace_catalog_state`, `marketplace_catalog_config` no SQLite.
  - Consumo de `v3/extensions.json`, `v3/marketplaces.json`, `compatibility.json` e fontes `marketplace.json` (`github:`, `git+`, `file://`), com limite de resposta (2 MiB) e paginação por cursor.
  - Padrão *stale-while-revalidate*: se TTL expirar, serve projeção em cache marcando `stale = true`, dispara refresh em background e emite evento em `/api/events`.
  - Endpoints `/api/marketplace`, `/api/marketplace/sections`, `/api/marketplace/entries/:id`, `/api/marketplace/refresh` e `/api/marketplace/sources*`.
- **Critério de aceite:** Testes com servidor HTTP mockado cobrindo catálogo v3 válido, fonte indisponível (`stale = true` + `last_error`), paginação por cursor e fontes customizadas.

### Passo 7 — UI de Marketplace e CLI (`web/src/`, `wave-cli`)
- **Arquivos:** `web/src/marketplace.tsx`, `web/src/app.tsx`, `web/src/settings.tsx`, `web/src/api.ts`, `crates/wave-cli/src/main.rs`
- **Escopo:**
  - Aba `Marketplace` (seções/busca, toggle Plugins/MCPs, detalhe com preview de permissões/inputs/secrets, aba/lista de Instalados com enable/disable por perfil, update e remove).
  - Gerenciamento de fontes de marketplace em `Settings` (feed, presets, custom, estado stale/diagnósticos).
  - Invalidação automática via `EventSource('/api/events')`.
  - Subcomandos `wave marketplace {search, info, refresh, sources}` e `wave extension {list, install, remove, update, enable, disable}`.
- **Critério de aceite:** `cargo test`, `cargo clippy --all-targets`, `cargo fmt --check`, typecheck TS, build embutido e verificação de fluxo ponta-a-ponta na UI.

### Passo 8 (Futuro / Sob demanda) — Runtime de Subprocessos JSON-RPC 2.0 e Host API
- **Escopo:** Quando houver necessidade de extensões com ferramentas customizadas fora de MCP, provedores de modelo dinâmicos (`model.source`) ou views na UI (`view.provider`), portar o protocolo `initialize` JSON-RPC 2.0 sobre stdio, supervisão com backoff, sanitização de ambiente e Host API com gate de capacidades.
