---
id: TL-286
title: Transport in the bottom bar
status: done
summary: Record, two plays, pause, stop, jumps, loop, speed and the playhead's place sit in the bottom bar on every page; playback runs beside a recording.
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
  - crates/tests/sw_sound_import_testkit/tests/it/lane.rs
media:
  - crates/product/scopewright/tests/snapshots/record_panel.png
related: [TL-376, TL-356, TL-5, TL-233, PLAT-21, PLAT-74]
agents:
  area: sound
  can: Play the timeline with its sound from any time and at a chosen speed, and pause it.
  reach: [view.play, view.pause]
  lacks: An agent plays only while the person follows it.
  words: [playback, listen, speed]
---

- The record button is grey while nothing records, and red while any open session does. It opens and closes
  the Record panel (REC-21), docked in the left panel (vhrd_egui CHR-37). It starts and stops nothing itself.
- The other controls act on playback alone, over any track: a recording goes on. One that cannot act is off and says
  why.
- They show the timeline that plays, else the one shown last. A timeline on a page not shown plays on.
- While the session records, a playhead that plays holds the view, and pause leaves the view there. Stop, or the
  follow button, takes it back to the recording.
- The two plays and the jumps: TL-356.
- Play from where no track with sound stands moves on in silence, and the sound starts where the playhead reaches it.
- The sound of a take that still records plays behind its newest sample: TL-376.
- The demo loop plays only while the Timeline page shows.
