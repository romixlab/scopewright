---
id: PLAT-73
title: A closed project's tiles
status: done
summary: Closing a project closes its tiles, in every window.
code:
  - crates/ui/sw_timeline_ui/src/linked.rs
  - crates/product/scopewright/src/window.rs
  - crates/domain/sw_commands/src/window.rs
tests:
  - crates/product/scopewright/tests/it/closed_tiles.rs
related: [PLAT-8]
---

- A closed project's tables, histograms, XY views and bound spectra close with it, on every page and in every window. A
  tile of another project or of none stays, such as the timeline and the devices.
- A tile whose project is not open, such as one an old layout brings back, stays and says that no open project holds
  what it shows. One whose tape was removed stays too, since an undo brings the tape back.
