---
title: Plugin settings are asked on install
type: feature
---

The `userConfig` fields of a Claude plugin become extension inputs: sensitive fields are stored as secrets, the others as text, and `${user_config.name}` in an MCP server uses the value given. The Marketplace also shows the display name of a plugin when its source provides one.
