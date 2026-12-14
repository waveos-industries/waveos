---
title: Terminal keeps the writer lock and agent errors keep their message
type: fix
---

A command typed while the terminal shell was still starting no longer runs without the workspace writer lock. When an agent process exits, the error now includes what it wrote to stderr.
