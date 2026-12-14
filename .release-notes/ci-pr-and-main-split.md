---
title: Separate PR policy checks from main CI and scope heavy release builds
type: change
---

Pull request title and release-note policy checks now run in a dedicated workflow so editing PR metadata does not re-trigger full Rust, web, and security builds. Pull request CI keeps Linux Rust gates, frontend checks, and dependency security audits while scoping macOS runs and release-archive rehearsals to `main` and manual dispatches, with Bun and Go caches added to speed up frontend contract checks.
