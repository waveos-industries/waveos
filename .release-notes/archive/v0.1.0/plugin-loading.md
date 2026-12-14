---
title: More plugins load their skills and MCP servers
type: fix
---

A plugin that has both `.claude-plugin/plugin.json` and a root `plugin.json` is now read from the Claude manifest. An MCP server that WaveOS cannot accept is skipped with a note instead of refusing the whole plugin.
