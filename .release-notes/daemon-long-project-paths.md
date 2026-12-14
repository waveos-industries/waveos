---
title: Start the daemon in projects with long paths
type: fix
---

When the project path is too long for a Unix socket, the daemon now uses a short socket in a per-user directory under the system temporary folder (mode 0700, owner checked). If the daemon fails to start, `wave daemon start` shows its error and keeps the output in `.waveos/daemon.log`.
