---
title: Update Quinn dependencies to resolve security advisories
type: fix
---

Update quinn-proto to 0.11.19 and quinn-udp to 0.5.16, including their required transitive dependencies. Full Cargo.lock auditing now reports no known vulnerabilities, resolving the eight RustSec advisories detected in the previous lockfile.
