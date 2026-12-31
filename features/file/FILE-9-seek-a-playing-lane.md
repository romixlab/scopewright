---
id: FILE-9
title: Seek a playing lane from a linked view
status: done
summary: A cursor put in the timeline that plays, a table or a histogram seeks the lane playing.
code:
  - crates/ui/sw_timeline_ui/src/play.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/linked.rs
agents:
  inside: how a click moves the place that plays
---

Off the lane it lets the player go; it never snaps back to the playhead. A cursor put in another timeline leaves it
playing (TL-316).

- Done: `Playback::drive` takes in the linked view first (`sw_timeline_ui/src/play.rs`); the player syncs its view
  before it reads the cursor (eventfull 6b976725, TL-104). Tests: `sw_timeline_ui/tests/it/linked.rs`.
