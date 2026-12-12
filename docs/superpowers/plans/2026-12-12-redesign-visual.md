# WaveOS Visual Redesign Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Bring the design approved on the canvas into the app without changing how screens behave.

**Architecture:** The change lives in `web/src` (CSS and components) and reuses the current color tokens. The wave gets its own component and a read-only daemon endpoint. A real terminal (PTY) is out of scope.

**Tech Stack:** React 19, TypeScript, plain CSS, Bun, Rust (axum, sqlx).

**Spec:** canvas "WaveOS — identidade visual", https://claude.ai/artifact/MFWx8ixPpze5EjWFP5tcQS

## Global Constraints

- Branch `feat/marketplace-parity`.
- One task at a time, stopping for review. Commit only when asked, `type: subject`, no attribution.
- No code comments.
- UI copy stays in Portuguese (pt-BR).
- Colors, light/dark theme, accent switcher, WaveOS icon, side menu, tabs and split panes stay as they are.
- File highlighting (`highlight.tsx`) does not change.
- Marketplace: every item keeps its own icon (`MarketplaceLogo` + `resolveIconUrl`, unchanged).
- A screen title is just its name, in the toolbar. No greeting and no large subtitle.
- Shared lines instead of shadowed cards. Square corners for structure; pill buttons, filters and states.
- Schibsted Grotesk for the interface, Spline Sans Mono for code and numbers, served by the daemon (the CSP blocks external fonts).
- Every step that touches `web/` ends with `make web` and `make assets-check` passing.

## Review Focus

- Project without `catalog/icons`: the Marketplace item shows the generic icon, not a broken image.
- Task with no events, or a single one: the wave draws the baseline, with no `NaN` in the SVG.
- Narrow window and split panes: rows wrap or scroll without clipping the primary button.
- Long task or package name: truncates with an ellipsis.
- All three accent colors in both themes: no unreadable text.

---

### Task 1: Visual foundation

**Files:**
- Modify: `web/src/styles.css`, `web/src/components.tsx` (`PageHead`), `web/index.html`, `crates/wave-daemon/src/web/mod.rs`
- Create: `web/src/fonts/` (latin woff2 and OFL license)

**Interfaces:**
- Produces: `--font-ui` and `--font-mono` variables; `PageHead` becomes the 48px screen toolbar, with the same props; `GET /fonts/{file}` routes for the embedded files.

- [ ] Embed the fonts and declare `@font-face`.
- [ ] Replace panel radius and shadow with shared borders; make buttons, chips and badges pills.
- [ ] Turn `PageHead` into a toolbar: accent dot, name, actions on the right.
- [ ] Run `make web && make assets-check && make lint` and check the three accent colors in both themes in the browser.

### Task 2: Sessions, Tasks and the open session

**Files:** Modify: `web/src/sessions.tsx`, `web/src/styles.css`

- [ ] Board with line-divided columns and a header in the state color; list grouped by state.
- [ ] Open session with a details panel on the right and a pill composer. The four tabs stay.
- [ ] Run `make web && make assets-check` and check board, list and session in the browser.

### Task 3: Wave and Overview

**Files:**
- Create: `web/src/wave.tsx`, `web/tests/wave.test.ts`
- Modify: `web/src/dashboard.tsx`, `web/src/sessions.tsx`, `web/src/styles.css`, `crates/wave-core/src/store.rs`, `crates/wave-daemon/src/web/mod.rs`

**Interfaces:**
- Produces: `GET /api/activity?since=<rfc3339>` → `{ "tasks": { "<id>": [{ "at": string, "kind": string }] } }`, going through the redactor like the other routes; `buildWave(points: string[], from: number, to: number, buckets: number): number[]` (heights from 0 to 1); `<Wave values={number[]} state={TaskState} />`.

The height is the number of events per interval, because that is the data that has timestamps. The design mentioned tokens.

- [ ] Tests: `buildWave([], 0, 100, 4)` returns `[0,0,0,0]`; one event in the middle returns a single value of `1`; an event outside the range is ignored; `from === to` returns zeros.
- [ ] Run `bun test` in `web/`, watch it fail, implement, watch it pass.
- [ ] Store test: only non-archived events from `since` onwards.
- [ ] Overview: task timeline table and the "Precisa de você", proof and budget footer, replacing the four counters.
- [ ] Run `make web && make assets-check && make test`.

### Task 4: Marketplace

**Files:** Modify: `web/src/marketplace/card.tsx`, `web/src/marketplace/index.tsx`, `web/src/styles.css`

- [ ] Grid with shared lines, pill filters, trust tier and action in the item footer.
- [ ] Keep each item icon at 38px on the card and at the large size in the detail view.
- [ ] Run `make web && make assets-check` and check in the browser, in this repository, that the icons show up.

### Task 5: Agents, Automations, Workspaces, Usage, Settings and New task

**Files:** Modify: `web/src/agents.tsx`, `web/src/automations.tsx`, `web/src/workspace.tsx` (`Worktrees`), `web/src/app.tsx` (usage), `web/src/settings.tsx`, `web/src/task-form.tsx`, `web/src/styles.css`

- [ ] Apply the List and Form templates from the design guide.
- [ ] Run `make web && make assets-check` and check each screen.

### Task 6: Files and Terminal (visual only)

**Files:** Modify: `web/src/workspace.tsx` (`Files`, `Terminal`), `web/src/styles.css`

**Interfaces:**
- Consumes: `POST /api/terminal` and `Snapshot.terminal`, unchanged.

- [ ] Terminal as a single surface: history with prompt and output, typing at the prompt itself, no welcome card.
- [ ] The same component docked below the code in Files, with a button and the `Ctrl+\`` shortcut.
- [ ] Run `make web && make assets-check` and check in the browser.

### Task 7: Wrap-up

**Files:** Create: `.release-notes/visual-redesign.md`

- [ ] Write the release note following the format of `.release-notes/marketplace-parity.md`.
- [ ] Run `make verify`.

## Out of scope

Integrated terminal with a persistent shell session (PTY, live output, tabs and split). It needs a new dependency, a real-time channel in the daemon and a security review, so it gets its own plan.
