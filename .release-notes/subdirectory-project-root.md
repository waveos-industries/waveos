---
title: Use the repository root when running wave from a subdirectory
type: fix
---

`wave init`, `wave ui` and the other commands find the repository root (the nearest folder with `waveos.toml` or `.git`) when run from a subdirectory, instead of asking you to run `git init`.
