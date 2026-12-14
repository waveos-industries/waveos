---
title: Marketplace is filled in every project
type: fix
---

The official catalog is now read from the WaveOS repository instead of a `catalog/` folder inside the open project, so new projects no longer get an empty Marketplace. The built-in `waveos-plugins` source is registered in every project, and `wave ui` and `wave marketplace search` refresh outdated sources on their own. The first load needs network access.
