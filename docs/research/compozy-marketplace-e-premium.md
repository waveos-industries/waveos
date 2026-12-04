---
title: Pesquisa Técnica — Marketplace e Funcionalidades Premium do CompozyOS
created: 2026-12-03
compozy_revision: 802fc1c50c2d1213601676860f35bc9291b8f9f1
status: research-only
---

# Pesquisa Técnica: Marketplace e Funcionalidades Premium do CompozyOS

## 1. Resumo dos achados e revisão analisada

- **Revisão analisada do CompozyOS:** `802fc1c50c2d1213601676860f35bc9291b8f9f1` (repositório local `<workspace>/compozy`, working tree limpo).
- **Marketplace (confirmado em runtime):** O CompozyOS possui um sistema completo e maduro de marketplace e ciclo de vida de extensões, cobrindo UI React (`web/src/routes/_app/marketplace*`, `web/src/systems/marketplace/`), API HTTP/UDS (`internal/api/httpapi/routes.go`, `internal/api/udsapi/routes.go`), CLI (`internal/cli/marketplace.go`, `internal/cli/extension.go`), daemon (`internal/daemon/`), motor de catálogo (`internal/marketplace/`), cache content-addressed por SHA-256 (`internal/marketplace/pluginsource/`), persistência SQLite (`33_extensions.sql`, `34_extension_dev_links.sql`, `41_marketplace.sql`) e runtime de extensões via MCP, recursos estáticos e subprocessos JSON-RPC 2.0 (`internal/extension/`, `internal/subprocess/`, `internal/extensionprotocol/`).
- **Tipos suportados (confirmado em runtime):** Dois formatos ativos de extensão: nativo `"compozy"` (`extension.toml` / `extension.json`) e portátil `"agent-plugin"` (`plugin.json`, `.claude-plugin/plugin.json`, `.codex-plugin/plugin.json`, `.cursor-plugin/plugin.json` — carregando apenas `skills` e `mcpServers`, e ignorando explicitamente `commands`, `agents` e `hooks`). Formatos v2 e feeds raiz isolados de MCP/skills foram aposentados (`catalog/README.md:26-27`).
- **Features Premium (conclusão explícita):** **Não identifiquei features premium próprias verificáveis nesta revisão.** O CompozyOS é software open-source sob licença **MIT** (`LICENSE:1-21`, `README.md:31-32,330-332`), declara explicitamente que *"Your subscriptions and API keys stay yours. CompozyOS resells no model access"* (`packages/site/components/landing/sections-open.tsx:85`), e não contém servidor de licenças, checkout/Stripe, tabelas de billing ou feature flags comerciais. Todas as ocorrências de termos como `quota`, `entitlement`, `tier`, `plan`, `pricing` e `license` no código referem-se a: (a) leitura de limites/quotas de assinaturas de terceiros do próprio usuário (Claude, Codex, Cursor, etc.), (b) limites operacionais locais (ex.: número de chaves de janela, rate limit do GitHub), (c) política local de ferramentas (`tools.policy`), (d) classificação de confiança no catálogo (`official`, `community`, `unverified`) ou (e) planos de execução internos (renomear perfil, exposição Tailscale).
- **Estado do WaveOS (confirmado):** O WaveOS (`<workspace>/waveos`) já possui daemon Axum em Rust (`crates/wave-daemon/`), core/router/budget em `crates/wave-core/`, cliente ACP (`crates/wave-acp/`), SQLite (`.waveos/state.db` com tabelas `tasks`, `events`, `documents`) e SPA React embutida (`web/src/`). Contudo, **marketplace, extensões, plugins, skills e servidores MCP estão completamente ausentes** — conforme explicitado em `README.md:32` e evidenciado pelo array vazio `"mcpServers": []` em `crates/wave-acp/src/lib.rs:266`.

---

## 2. Arquitetura e fluxo do marketplace

O fluxo completo combina **projeção local em SQLite** (para busca rápida e paginação por cursor mesmo offline/stale), **aquisição e cache content-addressed por SHA-256** (`pluginsource.Cache`), **orquestração transacional com compensação no daemon**, e **ativação isolada no runtime** (recursos estáticos, servidores MCP e subprocessos JSON-RPC 2.0).

```mermaid
flowchart TD
    UI["UI React (web/src/systems/marketplace/)"] -->|"HTTP /api/marketplace/* e /api/extensions/*"| API["HTTP / UDS API (internal/api/core/)"]
    CLI["CLI (compozy marketplace / extension)"] -->|"UDS / Daemon"| Daemon
    API -->|"privilegedMutationGuard()"| Daemon["Daemon Services (internal/daemon/)"]

    subgraph Catalogo ["Descoberta & Catálogo"]
        Daemon -->|"Browse / Sections / Refresh"| MktSvc["marketplace.Service (internal/marketplace/)"]
        MktSvc -->|"v3/extensions.json, v3/marketplaces.json, compatibility.json"| HTTPSrc["HTTPSource (2 MiB cap)"]
        MktSvc -->|"marketplace.json (.claude-plugin)"| PluginProj["PluginProjector (github / git+ / file)"]
        MktSvc -->|"TTL expirado -> refresh async"| SQLMkt[("SQLite: marketplace_catalog_* (41_marketplace.sql)")]
    end

    subgraph CicloVida ["Instalação, Atualização & Escopo"]
        Daemon -->|"PreviewInstall / Install / Update / Reinstall / Remove"| ExtLife["Daemon Lifecycle (extensions_lifecycle.go, etc.)"]
        ExtLife -->|"Download + SHA-256 + Hold()"| BlobCache["pluginsource.Cache (SHA-256, 1 GiB cap)"]
        ExtLife -->|"Trust Gate (official/community/unverified) + Gateway Digest"| Trust["marketplace_trust.go & consent.go"]
        ExtLife -->|"Transação + Rollback"| SQLExt[("SQLite: extensions, extension_installations, env_bindings, inputs, mcp_overrides (33_extensions.sql)")]
    end

    subgraph Runtime ["Runtime de Extensões"]
        ExtLife -->|"reload()"| ExtMgr["extension.Manager (internal/extension/manager.go)"]
        ExtMgr -->|"stdio JSON-RPC 2.0 + initialize handshake"| Subproc["Subprocesso (tools, models, forge, connectivity, views)"]
        ExtMgr -->|"stdio / Streamable HTTP"| MCP["MCP Runtime (internal/extensionmcp/)"]
        ExtMgr -->|"Path confinement"| StaticRes["Recursos Estáticos (skills, agents, loops, automation, layouts)"]
    end

    Daemon -.->|"SSE onCatalogChanged / onReconcile"| UI
```

### Exemplo rastreado ponta-a-ponta: Instalação via UI até Persistência e Runtime

1. **UI:** Na tela de detalhe (`/marketplace/$entryId`, `web/src/routes/_app/marketplace.$entryId.tsx`), o usuário aciona a instalação. O controlador chama `installMarketplaceExtension` em `web/src/systems/marketplace/adapters/marketplace-actions-api.ts:26-37`, enviando `POST /api/extensions`. (Antes disso, o fluxo de preview usa `POST /api/extensions/preview-install` para obter `inputs`, `declared_profiles` e `gateway_requirement_digest`.)
2. **API & Segurança:** A rota `POST /api/extensions` em `internal/api/httpapi/routes.go:295` passa por `privilegedMutationGuard()` e delega ao handler de extensões no daemon.
3. **Resolução de Escopo & Confiança:** No daemon, `daemonExtensionService.Install` (`internal/daemon/extensions_lifecycle.go:16-82`) resolve escopo (`global` ou `workspace` via `extensions_scope.go:28-95`), valida origem e confiança (`marketplace_trust.go:46-87` bloqueia `unverified` sem `cfg.Trust.AllowUnverified` + `allow_unverified: true`) e exige `confirm_gateway_digest` se houver seção `[gateway]` (`extensions_install_preview.go:91-113`).
4. **Aquisição & Staging:** O artefato é baixado/resolvido via `pluginsource.Cache` com verificação de digest SHA-256 (`ErrExtensionArchiveDigestMismatch`) e extraído em diretório staged.
5. **Persistência & Compensação:** `commitPreparedInstall` (`internal/daemon/extensions_lifecycle.go:85-100`) grava `extensions` e `extension_installations` (`33_extensions.sql:1-20, 98-112`), inputs não-secretos (`extension_inputs`) e referências de segredos (`extension_env_bindings`). Em seguida chama `reload` no `extension.Manager`. Se a ativação falhar, `commitPreparedInstall` executa rollback do registro no banco, inputs e arquivos no disco.
6. **Eventos & Testes:** Emite `ExtensionInstallCompleted` e registra evento de marketplace (falha ao gravar observação de marketplace apenas loga warning, sem reverter instalação já commitada — `extensions_marketplace_events.go:11-12`). Na UI, `use-cmd-palette-stream.ts:31-78` recebe SSE `onCatalogChanged`/`onReconcile` e invalida `extensionKeys.lists()`. Comportamento coberto por `internal/daemon/daemon_extension_distribution_e2e_integration_test.go`, `internal/extension/marketplace_lifecycle_test.go` e `web/src/systems/marketplace/marketplace-action-controller.test.tsx`.

---

## 3. Inventário de funcionalidades do marketplace

### 3.1 Navegação, busca, paginação, detalhe e fontes (UI)
- **Rotas TanStack Router:** `/marketplace` (`web/src/routes/_app/marketplace.tsx:10-13`, `marketplace.index.tsx:6-9`), `/marketplace/categories/$category` (`marketplace.categories.$category.tsx:7-17`), `/marketplace/installed` (`marketplace.installed.tsx:11-15`), `/marketplace/$entryId` (`marketplace.$entryId.tsx:6-19`).
- **Modos Browse (`web/src/systems/marketplace/components/marketplace-page.tsx:34-120`, `use-marketplace-browse.tsx:13-48`):** Alterna entre `"plugins"` (catálogo + prateleira de instalados + menu Add) e `"mcps"` (reutiliza `MCPServersManagementBody` de `@/systems/settings`).
- **Busca vs. Seções (`use-marketplace-page.ts:108-119`):** Busca vazia consulta `GET /api/marketplace/sections` (`per_section: 6`: *Featured* + categorias não vazias); busca com termo `q` alterna para `GET /api/marketplace` (`limit: 100`).
- **Paginação por cursor (`use-marketplace-category-page.ts:11-62`, `lib/query-options.ts:90-100`):** Usa `useInfiniteQuery` (`limit: 50`) com tratamento de cursor obsoleto via `STALE_CURSOR_RESTART` (reinicia silenciosamente da página 1 mantendo os itens visíveis até a chegada dos novos).
- **Configuração de fontes (`web/src/systems/settings/components/marketplace-source-row.tsx:54-120`):** Lista fontes por tipo (`feed`, `preset`, `custom`), exibe estado `stale`/degradado, contagem de plugins/instaláveis, `document_path`, `document_digest` e diagnósticos do daemon.
- **Polling & SSE:** Polling a cada `1_000 ms` enquanto `refreshing === true` (`lib/query-options.ts:49-50, 76`) e invalidação reativa via SSE (`use-cmd-palette-stream.ts:31-78`).

### 3.2 Tipos de itens suportados vs. aposentados
- **Nativo `"compozy"` (`FormatCompozy`, `internal/extension/manifest_load.go:47-59`, `manifest.go:118-130`):** Manifesto `extension.toml` ou `extension.json`. Suporta `skills`, `loops`, `agents`, `automation`, `layouts`, `hooks`, `tools`, `command_groups`, `cmd_palette`, `mcp_servers`, `publish`, `subprocess` e `capabilities.provides`.
- **Portátil `"agent-plugin"` (`FormatAgentPlugin`, `internal/extension/agentplugin/locate.go:17-22`, `manifest_agent_plugin.go:32-110`):** Detecta `plugin.json`, `.claude-plugin/plugin.json`, `.codex-plugin/plugin.json`, `.cursor-plugin/plugin.json`. Sintetiza um manifesto Compozy *resource-only*: carrega `skills` (`SKILL.md`) e `mcpServers` (stdio / Streamable HTTP + OAuth). Ignora explicitamente `commands`, `agents` e `hooks`, emitindo diagnóstico `ClientComponentIgnored` (`agentplugin/client.go:51-59`).
- **Legados/Aposentados (`catalog/README.md:22, 26-27, 41`):** Apenas a família `v3` é publicada; feeds raiz de MCP/skills, adaptadores semânticos v2 e listagens avulsas antigas foram aposentados. MCPs curados em `catalog/v3/extensions.json` são distribuídos como extensões nativas `"compozy"` declarando `resources.mcp_servers`.

### 3.3 Fontes, catálogos, cache e indisponibilidade
- **Catálogo oficial v3 (`internal/marketplace/types.go:12`, `source.go:68, 89-123`, `compatibility.go:19-50`):** `ManifestVersion = 3`. `HTTPSource` consome `<base_url>/v3/extensions.json`, `v3/marketplaces.json` (presets) e `compatibility.json` (vincula `feed_digest_sha256` e `minimum_versions` semver). Limite de resposta: `2 MiB` (`defaultMaxResponseBytes = 2 << 20`, `source.go:17`) com decodificação JSON estrita (`decodeStrict`).
- **Fontes de plugins (`internal/marketplace/pluginsource/reference.go:35-99`, `document.go:68-100`, `plugin_projection.go:14-20`):** Aceita `github:owner/repo`, `owner/repo`, `https://github.com/owner/repo`, `git+https://...` e `file:///...` / caminhos locais. Lê `marketplace.json` ou `.claude-plugin/marketplace.json` (limite `2 MiB`), projeta até `1000` plugins (`maxProjectedPlugins`) com até `4` resolvers concorrentes (`maxPluginResolves`) e orçamento de `10 minutos` (`pluginRefreshBudget`).
- **Precedência e restrições (`internal/marketplace/source_config.go:39-103`, `reference.go:22-25`, `api/core/marketplace_sources.go:233-234`):** Ordem: 1) `compozy-catalog` (`feed`, sempre ativo), 2) `presets` (`v3/marketplaces.json`, toggle on/off via `cfg.PluginSources`, remoção bloqueada com HTTP 403 `ErrSourcePresetReadonly`), 3) `custom` (adicionados pelo usuário). Nomes `"compozy"` e `"compozy-catalog"` são reservados.
- **Cache de blobs & resiliência (`pluginsource/cache.go:19-100`, `marketplace/service.go:128-143`):** Cache content-addressed por SHA-256 (`DefaultMaxCacheBytes = 1 GiB`) com staging atômico (`.pending-*` + `Sync`) e `Hold()` RWMutex contra evicção durante preview/install. Quando o TTL expira, `BrowseFiltered` serve o cache existente marcando `Stale = true` e dispara refresh assíncrono; falhas gravam `stale = 1`, `last_error` (truncado em `1024` bytes) e `error_class` (`network`, `timeout`, `canceled`).

### 3.4 Ciclo de vida completo
- **`inspect`:** `POST /api/extensions/preview-install` (`extensions_install_preview.go:13-89`), `POST /api/marketplace/sources?dry_run=true`, `compozy marketplace info`. Baixa/inspeciona sem persistir e retorna `inputs`, `gateway_requirement_digest`, `declared_profiles`, `placements`.
- **`install`:** `POST /api/extensions` -> `daemonExtensionService.Install` (`extensions_lifecycle.go:16-82`), `compozy extension install`. Verifica digest, faz staging, persiste registro/escopo/inputs/segredos e recarrega o runtime.
- **`configure`:** `PUT/DELETE /api/extensions/:name/secrets` (`routes.go:301-302`), `inputs` em install/update (`extensions_install_inputs.go`), `extension_mcp_overrides`.
- **`enable / disable`:** `PUT /api/extensions/:name/enablement` (`extensions_enablement.go:43-92`), `compozy extension enable/disable`. Alterna `extension_profile_enablement` por perfil, valida inputs obrigatórios e recarrega runtime.
- **`update`:** `PUT /api/extensions/:name` e `POST /api/extensions/update` (`extensions_update_batch.go`), `compozy extension update`. Preflight, staging em disco, commit e reload com rollback em caso de erro; lote processa itens independentemente.
- **`reinstall`:** Acionado por `Install` quando a extensão já existe no registry (`extensions_reinstall.go:15-89`). Se o digest bater e não houver nova confirmação de gateway, apenas anexa o novo escopo/inputs; caso contrário executa `Reinstall` transacional.
- **`remove`:** `DELETE /api/extensions/:name` (`extensions_installed_remove.go:17-63`), `compozy extension remove`. Se houver múltiplos vínculos de escopo, apenas desanexa `(profile_id, workspace_id)` e aposenta alocações MCP órfãs; no último vínculo, desinstala o pacote e apaga arquivos.

### 3.5 Escopos, identidade e precedência
- **Pacote único vs. vínculos de escopo (`33_extensions.sql:1-20, 96-112`):** `extensions` armazena o pacote uma única vez (PK `name`). `extension_installations` armazena vínculos `(extension_name, profile_id, workspace_id)`, onde `('', '')` representa escopo global / todos os perfis. Triggers garantem integridade referencial com `profiles` e `workspaces` e fazem cascade delete.
- **Resolução e autorização de escopo (`internal/daemon/extensions_scope.go:28-95`):** `scope` aceita `"global"` (proíbe `workspace_id`) ou `"workspace"`. Atores não-operadores são restritos ao seu `actor.Scope.WorkspaceID` e `actor.ReadScope.ProfileID` (`taskpkg.ErrPermissionDenied`).
- **Configurações e habilitação por escopo:** `extension_env_bindings`, `extension_inputs` e `extension_mcp_overrides` são todos particionados por perfil e `workspace_id`. `ExtensionInfo.Enabled` é uma projeção calculada (`registry_types.go:27-29`); o estado real reside em `extension_profile_enablement`.
- **Identidade de origem (`internal/marketplace/origin.go:14-48`):** `Origin{SourceRef, EntryID}` define a identidade de aquisição independentemente do nome de exibição da fonte.

### 3.6 Runtime, contratos IPC e interoperabilidade
- **Subprocesso JSON-RPC 2.0 (`internal/subprocess/transport.go:25-37`, `handshake.go:33-80`):** Transporte sobre `stdio` com `$/cancelRequest` e códigos específicos (`-32001` capability denied, `-32003` not initialized, `-32004` shutdown).
- **Handshake `initialize`:** Daemon envia `protocol_version: "1"`, `session_nonce`, `extension{name, version, source_tier}`, `capabilities` (`provides`, `granted_permissions`, `granted_resource_kinds`, `granted_resource_scopes`), `methods` e `runtime` timeouts. Extensão responde `accepted_capabilities`, `implemented_methods`, `supported_hook_events`.
- **Supervisão e ambiente (`internal/extension/manager.go:38-83`):** `initializeTimeout = 15s`, `healthCheckInterval = 30s`, `healthCheckTimeout = 5s`, `shutdownTimeout = 10s`, `DefaultRestartFailureThreshold = 5`, backoff máximo `60s`. Ambiente sanitizado com `safeSubprocessEnvKeys` (`PATH`, `HOME`, `USER`, `TMPDIR`, `LANG`, etc.) + `env` + `secret_env`.
- **Métodos Daemon → Extensão (`internal/extensionprotocol/capabilities.go:28-74`):** `tool.provider` (`provide_tools`, `tools/call`), `model.source` (`models/list`), `loop.watch_source` (`watch/poll`), `heartbeat.source` (`heartbeat/source_poll`), `connectivity.provider` (`connectivity/{establish,status,teardown}`), `forge.provider` (`forge/{capabilities,status,pr_search,pr_read,pr_create}`), `view.provider` (`view/{open,event,close}`).
- **Host API Extensão → Daemon (`internal/extension/host_api_dispatch.go:15-59`, `host_api_methods_gen.go`):** Gate por `capChecker.CheckHostAPI(grantID, method)` e rate limiter (`h.limiter` e `h.viewLimiter` para `view/patch`), cobrindo `sessions/*`, `observe/health`, `logs/list`, `skills/list`, `models/*`, `agents/soul/*`, `agents/heartbeat/*`, `view/patch`, `automation/*`, `tasks/*`, `resources/*`, `clarify/ask`.
- **MCP & Recursos estáticos:** Servidores MCP (`internal/extensionmcp/`) e recursos (`skills`, `loops`, `agents`, `automation`, `layouts`) com confinamento de path (`ErrPathEscapesExtensionRoot`).

### 3.7 Confiança, permissões e segredos
- **Tiers & Trust Gate (`internal/extension/marketplace_trust.go:46-87`):** `"official"` e `"community"` são `verified`; `"unverified"` e side-loads locais (`ValidateUnverifiedSideLoad`) são `blocked`, exceto quando `cfg.Trust.AllowUnverified` no daemon **e** `allow_unverified: true` na requisição estão ativos.
- **Integridade & Gateway:** SHA-256 validado no cache e contra `expected_digest`; manifests com `[gateway]` exigem `confirm_gateway_digest` igual ao calculado no preview (`extensions_install_preview.go:91-113`).
- **Consentimento (`internal/extension/consent.go:16-39`):** `DeriveConsentAreas` traduz `permissions.requires` em pares `(Area, Access)` legíveis para o operador.
- **Segredos (`catalog/README.md:48-53`, `33_extensions.sql:31-80`):** Inputs `secret` exigem `secret_env`, proíbem `url_query` e valores `default`, e são gravados como `secret_ref` em `extension_env_bindings` (nunca em texto puro em `extension_inputs`).
- **Proteção de rotas (`routes.go:275-309`):** Mutações usam `privilegedMutationGuard()`; escrita remota de habilitação por perfil é bloqueada (`ProfileRemoteWriteForbidden`).

### 3.8 Tratamento de falhas, APIs, persistência e testes
- **Compensações:** `stageExtensionDirReplacement` + `RollbackCandidate` em updates/reinstalls (`marketplace_update_commit.go:31-50`), `commitPreparedInstall` em instalações, `rollbackProfileEnablement` em enablement e `rollbackInstalledDetach` em remoção. Atualização em lote (`extensions_update_batch.go:14-45`) isola falhas por item.
- **Recuperação no boot (`manager_lifecycle.go:30-78`):** `Manager.Start` carrega `registry.List()` e `ListDevLinks()` isolando falhas individuais no snapshot de status sem derrubar o daemon.
- **APIs HTTP/UDS (`internal/api/httpapi/routes.go:270-310`, `udsapi/routes.go:303-316`), CLI (`internal/cli/marketplace.go`, `extension.go`) e Native Tools (`native_marketplace_tools.go`, `native_extension_tools.go`):** Superfície completa documentada e testada.
- **Persistência SQLite:** `41_marketplace.sql` (`marketplace_catalog_entries`, `marketplace_catalog_state`, `marketplace_catalog_config`), `33_extensions.sql` (`extensions`, `extension_installations`, `extension_env_bindings`, `extension_inputs`, `extension_mcp_overrides`), `34_extension_dev_links.sql` (`extension_dev_links`).
- **Suíte de testes:** Cobertura extensa em Vitest/RTL (`web/src/systems/marketplace/**/__tests__/*.test.*`) e Go unit/integration/E2E (`internal/marketplace/*_test.go`, `internal/extension/*_test.go`, `internal/daemon/*_test.go`, `internal/cli/*_test.go`).

---

## 4. Matriz de premium/monetização

**Conclusão explícita:** **Não identifiquei features premium próprias verificáveis nesta revisão.**

- **Escopo pesquisado:** `internal/`, `cmd/`, `web/`, `desktop/`, `packages/site/`, `sdk/`, `extensions/`, `catalog/`, `docs/`, `.github/`, `config.toml`, `go.mod`, `package.json`, `.goreleaser.yml`, `LICENSE`, `README.md`, `PRODUCT.md`, `DESIGN.md`.
- **Lacunas observadas:** Não há servidor de licenças, validação de chaves comerciais, integração Stripe/checkout, tabelas de faturamento/entitlements comerciais no SQLite ou serviço de feature flags pagas.
- **Nota sobre histórico de distribuição:** `packages/site/content/blog/posts/introducing-compozyos.mdx:105-107` registra que um metadado antigo do GoReleaser chegou a mencionar `BSL-1.1` apesar do código ser MIT, corrigido na v0.3; `.github/workflows/release.yml:1057-1058` valida em CI que `@compozy/extension-sdk` publique com `"license": "MIT"`.

### Itens analisados e descartados (falsos positivos)

| Candidato / Termo | Classificação | Mecanismo real no código | Dependência externa | Evidência (`compozy/...`) |
| :--- | :--- | :--- | :--- | :--- |
| **Provider Usage (`quota`, `subscription`, `plan`)** | Assinatura/quota de provedor de IA de terceiros | Lê limites e janelas de reset locais das contas do usuário (Claude, Codex, Cursor, Gemini, etc.) apenas para exibição; não bloqueia features do CompozyOS | APIs/CLIs locais dos provedores | `internal/providerusage/doc.go:1-5`, `models.go:5-80`, `packages/site/content/docs/agents/provider-usage.mdx:1-50` |
| **Upstream `403 not entitled` / `quota_exceeded`** | Classificação de erro de provedor de IA | Classifica falhas da API do modelo para evitar retries cegos | Provedor LLM externo | `internal/providers/classify.go:260,276`, `internal/daemon/loop_prompt_failure.go:18-21,74,86` |
| **Model Catalog Pricing (`modelsdev.go`)** | Estimativa de custo de tokens | Calcula custo estimado em USD (`input`, `output`, `cache_read`, etc.) na UI de observabilidade | Nenhuma para acesso | `internal/modelcatalog/modelsdev.go:324-325`, `web/src/systems/dashboard/components/home-usage-chart.tsx:62` |
| **Marketplace `tier` e `License`** | Confiança/proveniência e metadado OSS | `tier` é `"official" \| "community" \| "unverified"`; `License` é string informativa (ex.: `"MIT"`). Sem itens pagos | Nenhuma | `catalog/sources.json:11,26`, `catalog/v3/extensions.json:18,39`, `internal/marketplace/projection.go:33` |
| **Pacotes `stripe` e `posthog` no catálogo** | Integração gratuita com MCP de terceiros | Wrappers gratuitos no catálogo para servidores MCP externos da Stripe/PostHog | Conta externa do usuário no serviço | `catalog/packages/stripe/extension.toml:1-11`, `catalog/packages/posthog/extension.toml:3` |
| **`advertisedEntitlement`** | Controle local de política de ferramentas | Verifica se MCP/extensão está habilitado e permitido em `tools.policy` local | Nenhuma | `internal/tools/advertised_catalog.go:11,97,107`, `internal/mcp/hosted_activation.go:32` |
| **Quotas locais (`ErrKeyQuota`, `forgeQuota`, `config.toml`)** | Limite operacional / proteção de rate limit | Limita chaves de client state (`512` por workspace), polling de forge/GitHub e limites de loop (`iteration_cap = 50`) | GitHub/Forge API (no caso de forge) | `internal/clientstate/errors.go:17-18`, `internal/extension/forge_quota.go:22-60`, `config.toml:64-65,121-151` |
| **`internal/profile/plans.go`** | Plano de execução interno | `PrepareRename` / `RenamePlan` / `DeletePlan` para renomear/excluir perfis locais no disco/DB | Nenhuma | `internal/profile/plans.go:18-100` |
| **`TierPrivate` / `TierPublic` (`gateway.go`)** | Nível de exposição de rede | Controla tailnet vs. Tailscale Funnel na extensão Tailscale | Tailscale | `internal/api/contract/gateway.go:69-100`, `extensions/connectivity/tailscale/provider.go:37-133` |
| **`docs/gtm/ecosystem/extension-opportunities.md`** | Proposta / mapa de ecossistema | Documento explicitamente marcado *"not a committed roadmap"*; `A2` classifica serviços externos pagos (ex.: SharePoint) | Nenhuma em runtime | `docs/gtm/ecosystem/README.md:11-13`, `extension-opportunities.md:12,71` |
| **Feature flag (`daemon_test.go`), `upgrade` (`desktop/`), `pro: true` (`.goreleaser.yml`)** | Config local / migração / ferramenta de build | Flag `cfg.Skills.Enabled`, migração local de schema/histórico e licença do GoReleaser Pro para build de release | GoReleaser Pro no CI | `internal/daemon/daemon_test.go:6161`, `desktop/src/boot/bootstrap-state.ts:50-51`, `.goreleaser.yml:4` |

---

## 5. Comparação com o WaveOS

| Capacidade | Status no WaveOS | Evidência no WaveOS (`waveos/...`) | Referência equivalente no CompozyOS (`compozy/...`) |
| :--- | :--- | :--- | :--- |
| **Marketplace UI & Navegação** | **Ausente** | Abas atuais em `web/src/app.tsx:15-26` (`home`, `sessions`, `tasks`, `agents`, `automations`, `worktrees`, `files`, `terminal`, `budget`, `settings`) sem rota/tela de marketplace | `web/src/routes/_app/marketplace*`, `web/src/systems/marketplace/` |
| **Catálogo, Fontes & Cache SHA-256** | **Ausente** | `README.md:32` registra explicitamente que o marketplace não foi portado | `internal/marketplace/`, `internal/marketplace/pluginsource/` |
| **Sistema de Extensões & Ciclo de Vida** | **Ausente** | `crates/` (`wave-core`, `wave-acp`, `wave-cli`, `wave-daemon`) sem qualquer módulo de extensão/plugin | `internal/extension/`, `internal/daemon/extensions_*`, `33_extensions.sql` |
| **Servidores MCP** | **Ausente (stub no ACP)** | `"mcpServers": []` hardcoded em `crates/wave-acp/src/lib.rs:266` | `internal/extensionmcp/`, `internal/mcp/`, `agentplugin/mcp` |
| **Skills & Recursos Portáteis (`agent-plugin`)** | **Ausente** | `documents` em `crates/wave-core/src/store.rs:29` armazena apenas `"agents"`, `"terminal"`, `"schedules"` (`web/src/mod.rs:186-188`) | `internal/extension/agentplugin/`, `manifest_agent_plugin.go` |
| **Subprocessos de Extensão (JSON-RPC 2.0)** | **Ausente** | `wave-acp` fala JSON-RPC ACP v1 apenas com agentes (`codex`/`claude`), não com plugins/ferramentas | `internal/subprocess/`, `internal/extensionprotocol/` |
| **Configuração de Agentes & Políticas** | **Parcial (base distinta)** | `web/src/agents.tsx:8-24` e `crates/wave-core/src/config.rs:5-126` configuram `fast`/`deep` (`acp` ou `openai`) e políticas | `catalog/` + perfis + `extension_profile_enablement` |
| **Orçamento, Quotas & Billing** | **Parcial (orçamento técnico, sem billing)** | `store.rs:180-205` faz reserva atômica por tarefa (`cost_ceiling_micros`, `token_budget`); `web/src/settings.tsx` exibe `Budget` | Sem billing comercial; `providerusage` lê quotas externas de provedores |

---

## 6. Recomendações de portabilidade para Rust

1. **Preservar formatos externos de entrada (interoperabilidade máxima, baixo atrito):**
   - **Suporte a `agent-plugin` (`plugin.json` / `.claude-plugin/plugin.json`) como primeiro alvo:** É um contrato simples (JSON + diretórios `skills/` e `mcpServers`) que já dá ao WaveOS acesso imediato a skills e MCPs do ecossistema sem precisar reimplementar toda a superfície `compozy` v3 de uma vez.
   - **Preservar compatibilidade de leitura com `v3/extensions.json` e `marketplace.json`:** Manter o mesmo schema JSON permite consumir catálogos e fontes Git/GitHub existentes.
2. **Alavancar o que o WaveOS já tem (`wave-acp` e `wave-daemon`):**
   - `crates/wave-acp/src/lib.rs:266` já envia `mcpServers` no `session/new`. Conectar extensões MCP instaladas diretamente nesse campo entrega valor imediato aos agentes ACP sem inventar um novo protocolo de sessão.
   - O padrão atual de SQLite + SSE (`/api/events` em `crates/wave-daemon/src/web/mod.rs:101, 194-216`) mapeia diretamente para o padrão de projeção local + invalidação reativa da UI do Compozy.
3. **Alternativas e tradeoffs arquiteturais (decisões em aberto):**
   - **Subprocessos JSON-RPC 2.0 vs. MCP-only inicialmente:**
     - *Opção A (Recomendada para fase inicial):* Suportar apenas recursos estáticos (`skills`) + `mcpServers` (`stdio` / HTTP) + `extension.toml` enxuto. Reduz drasticamente o escopo em Rust (sem precisar portar Host API completa, `view.provider` e `forge.provider` logo no início).
     - *Opção B (Paridade completa):* Portar `internal/subprocess/` + `internal/extensionprotocol/` (`initialize` handshake + Host API). Necessário apenas se o WaveOS precisar de extensões de UI (`view/patch`) ou `connectivity.provider`/`model.source` fora de processo.
   - **Escopo de instalação (`global` vs. `workspace` vs. `profile`):**
     - O WaveOS ainda não tem múltiplos perfis/desktops como o Compozy (`README.md:32`). Começar com escopo `workspace` (`.waveos/`) + `global` (`~/.waveos/` ou config global) evita complexidade prematura de triggers multi-perfil, mantendo a chave `(extension_name, workspace_id)` extensível para perfis no futuro.
   - **Armazenamento de segredos (`secret_env`):**
     - O WaveOS hoje usa `api_key_env` (nome de variável de ambiente em `config.rs`) para não gravar segredos no SQLite. Manter o contrato do Compozy de guardar apenas `secret_ref` / nome da env no SQLite (nunca o valor em plaintext) preserva a postura de segurança atual do WaveOS.

---

## 7. Sequência sugerida de implementação e critérios de aceite verificáveis

1. **Etapa 1 — Modelo de domínio, schema SQLite e gerenciador de MCP/Skills instalados (sem marketplace remoto)**
   - *Escopo:* Tabelas equivalentes a `extensions`, `extension_installations`, `extension_inputs`, `extension_env_bindings` (simplificadas para `global` / `workspace`); leitura de manifest `agent-plugin` (`skills` + `mcpServers`) e `extension.toml` básico; injeção de `mcpServers` instalados no `wave-acp` (`session/new`).
   - *Critérios de aceite:* Teste de integração Rust instala um pacote local `file://` com `SKILL.md` e `mcpServers`, verifica persistência no SQLite, confinamento de path e presença do servidor MCP no payload `session/new` do `wave-acp`.
2. **Etapa 2 — Cache SHA-256, Trust Gate e ciclo de vida transacional (`preview`, `install`, `update`, `remove`)**
   - *Escopo:* Cache content-addressed por digest SHA-256, staging atômico com rollback em falha, gate de confiança (`official`/`community` vs. `unverified` bloqueado por padrão), e bloqueio de inputs `secret` fora de `secret_env`.
   - *Critérios de aceite:* Testes automatizados comprovando: (a) rejeição de digest inválido, (b) bloqueio de item `unverified` sem opt-in explícito, (c) rollback completo de DB e disco quando a ativação falha após download.
3. **Etapa 3 — Serviço de Catálogo & Fontes (`v3/extensions.json`, `marketplace.json`, refresh stale-while-revalidate)**
   - *Escopo:* Projeção SQLite (`marketplace_catalog_*`), fontes `feed`/`preset`/`custom`, paginação por cursor, busca e refresh assíncrono em background com emissão de eventos SSE em `/api/events`.
   - *Critérios de aceite:* Teste com servidor HTTP mockado simulando catálogo v3 válido, catálogo indisponível (servindo cache `stale = true` + `last_error`) e paginação por cursor.
4. **Etapa 4 — UI React no WaveOS (`web/src/`) e CLI (`wave-cli`)**
   - *Escopo:* Aba/rota `Marketplace` (browse, busca, detalhe com preview/inputs, instalados, fontes em `Settings`) e subcomandos CLI espelhando a API HTTP.
   - *Critérios de aceite:* Build `web` + `cargo test` passando; fluxo completo via API/UI validado com invalidação via SSE.
5. **Etapa 5 (Opcional / sob demanda) — Runtime de subprocessos JSON-RPC 2.0 e Host API**
   - *Escopo:* Handshake `initialize`, health check periódico, sanitização de `env` e métodos selecionados (`tool.provider`, `model.source`, `view.provider`).
   - *Critérios de aceite:* Teste E2E com fixture de subprocesso respondendo `initialize` e executando `tools/call` com timeout e restart limitado.

---

## 8. Incertezas e perguntas que o repositório não permite responder

1. **Modelo comercial futuro do WaveOS:** Como o CompozyOS é 100% MIT e não possui código de monetização/licenciamento, não há referência técnica no repositório para planos pagos, billing, telemetria de licença ou paywalls caso o WaveOS decida adotar algum modelo comercial.
2. **Infraestrutura externa de publicação do catálogo v3:** O repositório contém os arquivos estáticos em `catalog/v3/` e o cliente `HTTPSource`, mas o processo operacional/hosting externo que serve e assina/publica o feed remoto em produção não é totalmente observável apenas pelo código local.
3. **Escopo desejado no WaveOS para `agent-plugin` vs. extensões nativas:** É necessário decidir se o WaveOS adotará apenas MCPs e Skills portáteis (suficiente para grande parte dos casos de uso com ACP) ou se precisará também de extensões com UI própria (`view.provider` / `layouts`) e provedores de modelos/forge em subprocesso.
4. **Multi-perfil vs. workspace único no WaveOS:** O modelo atual do WaveOS opera sobre um workspace/projeto por instância. Se não houver plano de suportar múltiplos perfis no mesmo daemon, a modelagem de escopo das extensões pode ser simplificada.
