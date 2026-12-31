---
id: TL-280
title: The tile's light warns only while true
status: done
summary: The Timeline tile's yellow light warns only while the analyses cannot be read or a command of this project failed.
code:
  - crates/ui/sw_timeline_ui/src/analyse.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/warning.rs
agents:
  inside: when the timeline's light warns
---

A bug, fixed: the Timeline tile's yellow light kept warning that the analyses could not be read after they were
read again, and named a failed command of the project left.

- Done: a failed read's warning ends with the next good read, a failed command's with the next good command or
  another store (`sw_timeline_ui/src/analyse.rs`, `Warning`, `Analyses::poll`).
- Tests: `sw_timeline_ui/tests/it/warning.rs`.
