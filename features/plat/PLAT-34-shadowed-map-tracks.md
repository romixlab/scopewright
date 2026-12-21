---
id: PLAT-34
title: Shadowed map tracks
status: bug
summary: Two compared projects of the same device share track ids, so their map tracks hide each other's.
code:
  - crates/domain/sw_capture/src/compare.rs
---

Their map tracks hide each other's (TRK-21). A comparison places each project's anchored clocks by manual segments
instead; a clock only a map track anchors stays unplaced (`sw_capture/src/compare.rs`).
