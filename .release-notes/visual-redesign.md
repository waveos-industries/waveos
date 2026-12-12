---
title: New visual identity for the web interface
type: feature
---

Redesigned every screen of the web interface with shared lines instead of shadowed cards, a single toolbar per screen, pill buttons and states, and the Schibsted Grotesk and Spline Sans Mono typefaces served by the daemon. Colors, light and dark themes, accent selector, icon, side menu, tabs and split panes are unchanged, and Marketplace items keep their own icons. Task activity is now drawn as a wave in the new overview timeline, the session board and list, the open session, and automations, backed by `GET /api/activity`. Usage shows spend per day, backed by `GET /api/spend`. The terminal is now a real interactive shell running in a PTY, so `cd`, colors and interactive programs work, and it can be docked below the code in Files with `Ctrl+` followed by the backtick key. It opens over `GET /api/terminal/pty` and replaces `POST /api/terminal`, so manual commands no longer have a timeout, secret masking or a stored history; agents still cannot start while a command is running, and the terminal refuses input while an agent is active.
