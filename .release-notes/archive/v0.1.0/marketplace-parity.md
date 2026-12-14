---
title: Expanded Marketplace catalog, presets, brand icons, and modular UI
type: feature
---

Expanded the official WaveOS Marketplace catalog to 19 extensions across five categories (development, productivity, data, research, and finance) with 17 official brand icons served locally via `/api/marketplace/icons/{file}`. Added built-in external plugin marketplace presets (`claude-plugins-official`, `compozy-plugins`, `openai-codex`) loaded idempotently from `catalog/v3/marketplaces.json`, GitHub repository URL normalization, and the `spec-cycle` workflow kit (`schema_version = 2`). Refactored the Marketplace UI into modular components with brand logos, category filters, source filtering, category drill-down, a full extension detail view with live OAuth status and MCP tool probing, guided third-party trust confirmation, post-install OAuth setup prompts, and inline preset/source management.
