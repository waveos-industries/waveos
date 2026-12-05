---
title: Audit dependencies daily and propose verified security fixes
type: feature
---

Scheduled audits check the Cargo and both Bun lockfiles for known vulnerabilities, including transitive and development dependencies. An explicitly enabled automation can propose compatible fixes only after re-auditing, rebuilding assets and passing verification. Fixes remain subject to human review; approval and merge are never automatic. Missing upstream fixes or unavailable advisory data keep the audit failing for manual attention.
