---
id: PLAT-24
title: Track-less tape placement
status: bug
summary: A run with no track names no clock, so an opened project shows it where its own session put it, not by wall time.
code:
  - crates/domain/sw_session/src/stored.rs
related: [PLAT-19]
agents:
  inside: a fault in where a run without tracks stands
---

Code: `sw_session/src/stored.rs` (`closed_run`). Such a run counts in no span a timeline opens on
(`Run::is_placed`, `sw_session/src/extent.rs`).
