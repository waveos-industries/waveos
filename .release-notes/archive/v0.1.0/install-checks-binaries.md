---
title: Keep the working install when a download cannot run
type: fix
---

The install script now runs the downloaded `wave` and `wave-daemon` before replacing anything, and fails if either does not run, for example on Linux with glibc older than 2.34 or with musl.
