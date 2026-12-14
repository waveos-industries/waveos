---
title: Removed the openai-codex marketplace source
type: change
---

The built-in `openai-codex` marketplace source always failed with HTTP 404 because `openai/codex` does not publish a plugin catalog. It is no longer offered and is removed from existing projects on startup.
