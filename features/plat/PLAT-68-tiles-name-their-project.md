---
id: PLAT-68
title: Tiles name their project
status: done
summary: While tiles of more than one project are open, each tile's head carries a band in its project's colour, named in its tooltip.
code:
  - crates/ui/sw_timeline_ui/src/linked.rs
tests:
  - crates/product/scopewright/tests/it/project_layout.rs
agents:
  inside: how a tile shows the colour of its project
---

A view of a track belongs to the project that holds the track, the timeline to the project in front
(`sw_timeline_ui/src/linked.rs` `Owned`). The band comes from vhrd_egui (`Widget::owner`). Test:
`scopewright/tests/it/project_layout.rs`.
