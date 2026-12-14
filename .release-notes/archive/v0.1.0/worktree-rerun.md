---
title: Run a task again after removing its worktree
type: fix
---

Running a task whose worktree was removed now recreates the worktree from its existing `waveos/<ID>` branch instead of failing. Committing or removing the worktree of a loop task now acts on the loop run's worktree.
