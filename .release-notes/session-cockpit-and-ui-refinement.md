---
title: Unified session cockpit and refined web interface layout
type: feature
---

Streamlined the web shell and unified the session detail view into a single cockpit without leaving the active task.

- **Cleaner global shell and controlled tab strip:** Removed the duplicate accent switcher and `New task` action from the top bar, stopped fixed sidebar views from accumulating tabs (showing the tab strip only when multiple tabs or task sessions are open, with edge fade masks and pinned right-side actions), fixed floating tooltips appearing over labels when the sidebar is expanded, and automatically collapsed the main rail to compact icon mode when opening a task session.
- **Unified session cockpit:** Added status indicators, worktree badges, mini activity waves, and a quick `+ Nova tarefa` button to the session rail; added a collapsible right inspector with `Detalhes`, `Alterações` (live diff), and `Arquivos` tabs reusing the workspace views (with `Ver alterações` opening the diff tab in place and full-tab expansion preserving the active diff or selected file); integrated a collapsible bottom worktree terminal drawer toggled with `Ctrl+\``; added safe relative repository file links in conversation Markdown that open directly in the session file inspector; and formatted verification `argv` commands as readable, copyable single-line shell commands.
- **Visual cohesion across screens:** Replaced conflicting sharp-corner and pill styles with a consistent border-radius scale (`6px`/`8px`/`10px`), gave the task search input a clear container without a duplicate `⌘ K` hint, rebalanced the overview timeline proportions with a compact quiet-window state, added spacing and aligned empty states to the Kanban board, shortened long task IDs in list views, added a `Tokens / Gasto` switcher (auto-defaulting to tokens when recorded spend is `$0.00`) to the daily usage chart, fixed the truncated Marketplace search placeholder, and updated the Automations daemon copy.
