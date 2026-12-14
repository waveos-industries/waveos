---
title: Stop older WaveOS processes after an upgrade migrates the database
type: fix
---

A running `wave ui` or daemon from an older version stops writing to `.waveos/state.db` as soon as a newer `wave` migrates it, and shuts down with a message asking you to use the newer binary. `wave daemon start` and `wave task run --daemon` now report a daemon of a different version instead of saying it is already running or sending it work; stop it with `wave daemon stop` and start it again.
