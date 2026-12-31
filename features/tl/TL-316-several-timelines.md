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
  - crates/product/scopewright/tests/it/opens_still.rs
agents:
  inside: how several timelines keep their places
---

- Done: a tile keeps its window, zoom, lane scroll, playhead and follow while its project is open, also over a move to
  another window. The lane scroll and the playhead are saved with it in the project; opened again, each timeline shows
  all of the recordings (PLAT-8). The selection, the hover and the highlight are shared.
- Done: keys, the SpaceMouse, jumps and the bottom bar's transport go to the active timeline: the last one clicked,
  dragged, scrolled or focused (eventfull TL-316). One timeline sounds at a time.
- Done: *Link windows* in a timeline's settings puts them all on one window; it is off by default.
- Done: a click on a tile's header or its tab makes its timeline the active one (`sw_panels::tile::header_clicked`).
