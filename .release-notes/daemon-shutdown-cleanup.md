---
title: Clean up agent processes when the terminal is closed
type: fix
---

Closing the terminal (SIGHUP) now shuts down `wave ui` and the daemon the same way as Ctrl+C, stopping running agent and verification processes. A failed connection accept no longer stops the daemon.
