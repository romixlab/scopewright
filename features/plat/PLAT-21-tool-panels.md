---
id: PLAT-21
title: Tool panels
status: done
summary: Sources and Agents are tools at the foot of the left panel's rail (vhrd_egui CHR-37), drawn pressed while open; one is open at a time.
code:
  - crates/product/scopewright/src/app.rs
  - crates/product/scopewright/src/pages.rs
tests:
  - crates/product/scopewright/tests/it/pages.rs
  - crates/product/scopewright/tests/it/agents.rs
media:
  - crates/product/scopewright/tests/snapshots/sources_tool.png
  - crates/product/scopewright/tests/snapshots/agents_tool.png
---

The open tool fills the left panel, since no page has a panel of its own yet. A fresh layout picks Sources on the rail,
and a click opens it; a saved one keeps its open tool.

- The Agents tool draws the Agents panel itself: the waiting calls with their answers, actors, grants, the
  policy and the stop. The Agents widget shows the same in the centre, from the open-widget menu.
- Code: `crates/product/scopewright/src/app.rs`, `src/pages.rs` (`tools`). Tests: `tests/it/pages.rs`,
  `tests/it/agents.rs`, snapshots `tests/snapshots/sources_tool.png` and `agents_tool.png`.
