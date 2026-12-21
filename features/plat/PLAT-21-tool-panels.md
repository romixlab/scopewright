---
id: PLAT-21
title: Tool panels
status: done
summary: Sources is a tool at the foot of the left panel's rail (vhrd_egui CHR-37), drawn pressed while open.
code:
  - crates/product/scopewright/src/app.rs
  - crates/product/scopewright/src/pages.rs
tests:
  - crates/product/scopewright/tests/it/pages.rs
media:
  - crates/product/scopewright/tests/snapshots/sources_tool.png
---

The open tool fills the left panel, since no page has a panel of its own yet. A fresh layout picks Sources on the rail,
and a click opens it; a saved one keeps its open tool.

- The Agents panel was a tool here too; it is a window of the Edit menu now (PLAT-72).
- Code: `crates/product/scopewright/src/app.rs`, `src/pages.rs` (`tools`). Tests: `tests/it/pages.rs`,
  snapshot `tests/snapshots/sources_tool.png`.
