---
id: TL-247
title: A 3D mouse steers the timeline
status: done
summary: With spacenavd and a SpaceMouse, the puck slid along time pans it, across time scrolls the lanes, pushed or pulled zooms.
code:
  - crates/product/scopewright/src/puck.rs
  - crates/ui/sw_timeline_ui/src/puck.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/puck.rs
---

The timeline under the pointer takes it, else the one that had the pointer last; only while the app has the focus.
Without the device nothing moves.

- Done: vhrd_egui's ve_spacemouse reads the socket (`scopewright/src/puck.rs`); the timeline moves by what the
  app gives it (`sw_timeline_ui/src/puck.rs`), the lanes by eventfull's `Timeline::scroll_lanes` (its TL-251).
- Done: the axes, signs, dead zone and speeds are ve_spacemouse's shared `spacemouse.toml`, on the Settings
  window's 3D mouse page with Calibrate…; Linux and macOS only.
- Tests: `sw_timeline_ui/tests/it/puck.rs`; `scopewright/src/puck.rs` drives the real client on a fake spacenavd.
