---
id: TL-286
title: Transport in the bottom bar
status: done
summary: Record, play or pause, stop, rewind, loop, speed and the playhead's place sit in the bottom bar on every page; playback runs beside a recording.
code:
  - crates/ui/sw_timeline_ui/src/transport/mod.rs
  - crates/ui/sw_timeline_ui/src/transport/bar.rs
  - crates/ui/sw_timeline_ui/src/transport/unseen.rs
  - crates/ui/sw_timeline_ui/src/play.rs
  - crates/product/scopewright/src/record.rs
  - crates/product/scopewright/src/window.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/transport.rs
  - crates/product/scopewright/tests/it/transport.rs
  - crates/domain/sw_sound/tests/it/lane.rs
media:
  - crates/product/scopewright/tests/snapshots/sources_tool.png
related: [TL-5, TL-233, PLAT-21]
---

- The record button is grey while nothing records, and red with the word Recording while any open session does. It
  opens and closes Sources, docked in the left panel (vhrd_egui CHR-37). It starts and stops nothing itself.
- The other controls act on playback alone, over any track: a recording goes on. One that cannot act is off and says
  why.
- They show the timeline that plays, else the one shown last. A timeline on a page not shown plays on.
- While the session records, a playhead that plays holds the view, and pause leaves the view there. Stop, or the
  follow button, takes it back to the recording.
- Rewind goes to the start of the track that plays, and from there to the start of the session.
- Play from where no track with sound stands moves on in silence, and the sound starts where the playhead reaches it.
- Not yet: the sound of a take that still records. The player reads a stretch of a fixed length, so it needs a source
  that grows with the run. The playhead moves over such a take without its sound.
- The demo loop plays only while the Timeline page shows.
