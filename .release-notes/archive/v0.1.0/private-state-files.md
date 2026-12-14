---
title: Keep WaveOS state private and the project list intact
type: fix
---

`.waveos` and its lock folders are created readable only by you even when `waveos.toml` already exists. `~/.waveos/projects.json` is replaced atomically, so an interrupted write can no longer leave it truncated.
