---
id: TL-316
title: Several timelines, each its own place
status: done
summary: Each timeline of a project keeps its own window, playhead and scroll; keys and the transport go to the active one.
code:
  - crates/ui/sw_timeline_ui/src/place.rs
  - crates/ui/sw_timeline_ui/src/transport
  - crates/ui/sw_timeline_ui/src/puck.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/two_timelines.rs
  - crates/ui/sw_timeline_ui/tests/it/linked.rs
---

- Done: a tile keeps its window, zoom, lane scroll, playhead and follow, saved with it in the project. The selection,
  the hover and the highlight are shared.
- Done: keys, the SpaceMouse, jumps and the bottom bar's transport go to the active timeline: the last one clicked,
  dragged, scrolled or focused (eventfull TL-316). One timeline sounds at a time.
- Done: *Link windows* in a timeline's settings puts them all on one window; it is off by default.
- Open: a click on a tile's header does not make its timeline the active one.
