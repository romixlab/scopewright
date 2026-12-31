---
id: PLAT-34
title: Shadowed map tracks
status: bug
summary: Two compared projects of the same device share track ids, so their map tracks hide each other's.
code:
  - crates/domain/sw_compare/src/lib.rs
agents:
  inside: a fault in how a comparison finds the clocks of a device
---

Their map tracks hide each other's (TRK-21). A comparison places each project's anchored clocks by manual segments
instead; a clock only a map track anchors stays unplaced (`sw_compare/src/lib.rs`).
