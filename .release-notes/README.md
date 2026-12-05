# Release-note fragments

Add one uniquely named lowercase-hyphenated Markdown file here for each user-visible change. Use this strict single-line metadata format:

```markdown
---
title: Describe the user-visible result
type: feature
---

Explain the behavior and any configuration the user needs.
```

Types: feature, fix, change, breaking. Breaking changes also require a single-line `migration: ...` field. Quoted values use JSON string syntax; multiline YAML metadata is intentionally unsupported. Bodies may contain ordinary Markdown. No credentials or private account information belongs here.

Run `bun scripts/release-notes.ts validate`. On PRs, runtime/frontend changes require a newly added fragment or an explicit reviewed PR-body declaration `Release-Note: none — <reason>`. Docs-only and infrastructure-only changes are exempt. Changing only an archived fragment does not satisfy the policy.

Render with `bun scripts/release-notes.ts render VERSION [PREVIOUS_VERSION]`. Results are sorted by fragment ID, with no clock-dependent fields. Breaking changes require a major increment at/after 1.0, or a minor increment before 1.0.

Before release, move consumed fragments into `archive/vVERSION/` in a reviewed release-preparation change. Keep new unrelated fragments outside that archive. Validation never moves files. Release packaging requires the exact version archive to exist and be committed, and reads that inventory rather than future unreleased changes.
