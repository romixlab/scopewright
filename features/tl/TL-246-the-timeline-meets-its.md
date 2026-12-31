---
id: TL-246
title: The timeline meets its tile's edges
status: done
summary: The gap between tiles was gone, but the timeline sat 8 points inside its tile.
code:
  - crates/ui/sw_timeline_ui/src/lib.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/main.rs
agents:
  inside: the look of the timeline's tile
---

Its frame is flush now: vhrd_egui's `FrameSpec::flush` (its FRM-24), set in `sw_timeline_ui/src/lib.rs` (`frame_spec`).
Tests: `sw_timeline_ui/tests/it/main.rs` `the_timeline_fills_its_tile_to_the_edges`; the app's snapshots show it.
