---
id: PLAT-21
title: Tool panels
status: done
summary: Sources is a tool docked in the left panel (vhrd_egui CHR-37), opened and closed by the bottom bar's record button.
code:
  - crates/product/scopewright/src/app.rs
  - crates/product/scopewright/src/pages.rs
tests:
  - crates/product/scopewright/tests/it/pages.rs
media:
  - crates/product/scopewright/tests/snapshots/record_panel.png
related: [TL-286]
agents:
  inside: where the panel of sources sits
---

The open tool fills the left panel, since no page has a panel of its own yet. A fresh layout keeps
it closed; a saved one keeps its open tool. The rail holds the pages alone.

- The Agents panel was a tool here too; it is a window of the Edit menu now (PLAT-72).
- Code: `crates/product/scopewright/src/app.rs`, `src/pages.rs` (`tools`). Tests: `tests/it/pages.rs`,
  snapshot `tests/snapshots/record_panel.png`.
