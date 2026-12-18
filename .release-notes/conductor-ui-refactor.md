---
title: Streamlined Conductor-style web UI for navigation, home list, task creation, session review, and settings
type: change
---

Refactored the WaveOS web interface around active work without changing backend or API contracts:

- **Shell and command palette:** Reduced the sidebar dock to primary work views (`Início`, `Sessões`, `Tarefas`, `Automações`), a subordinated `Agentes` group (`Agentes`, `Marketplace`), and `Configurações` at the bottom, with top sidebar search (`⌘K`) and `+ Criar` actions. Simplified the menubar, routed the attention bell to `Início` filtered to tasks waiting on you, and added filter pills (`Tudo · Sessões · Tarefas · Ações · Configurações`) and a `Recentes` section to the command palette while preserving all views and saved tab layouts.
- **Operational Home and card-based task creation:** Replaced the dashboard cards with an operational task list (`HomeList`) featuring search, state filters, sorting, compact cost chips, and archived task restoration. Replaced the wide `TaskForm` modal with a focused `NewTaskPage` card with collapsed advanced options preserving all defaults and fields, and removed the obsolete `Dashboard` and `TaskForm` components.
- **Session cockpit, diff review, and verification:** Added a cycle status bar with contextual primary actions, a compact token/spend/attempts/ceiling status strip above the composer, named inspector tabs (`Detalhes · Arquivos · Alterações · Verificação`), a `Verificação` tab showing the latest verification status/output and repository PR template when present, and an in-session `Todas as alterações` diff review tab with per-file `Visualizado` state, collapsible unchanged context blocks, line/file review comments, and contextual follow-up submission.
- **Sectioned Settings:** Added searchable section navigation (`⌘F`) in Settings covering `Você`, `Uso e orçamento`, `Perfis`, `Agentes`, `Servidores MCP`, `Fontes do Marketplace`, and project policies/workspace, with the legacy `budget` view routing directly into the `Uso e orçamento` section.
