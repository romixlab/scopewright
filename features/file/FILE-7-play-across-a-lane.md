---
id: FILE-7
title: Play across a lane of files
status: done
summary: Space plays the files' runs on a lane as one.
code:
  - crates/domain/sw_sound/src/lane.rs
  - crates/ui/sw_timeline_ui/src/play.rs
  - crates/ui/sw_timeline_ui/src/lib.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/runs.rs
  - crates/domain/sw_sound/tests/it/lane.rs
---

Play starts at the cursor, is silent over a gap and goes on into the next file.

- Done: `LaneSound` reads every shown run of a track as one sound at any shape (`sw_sound/src/lane.rs`). Where runs
  overlap, the one drawn on top plays. The timeline plays it (`sw_timeline_ui/src/play.rs`).
- Done: the timeline's run reaches the end of the last run, also of a file placed past the session's time. Play from
  a cursor there no longer jumps to 0 (`Commands::runs_end`, `sw_timeline_ui/src/lib.rs`).
  Tests: `sw_timeline_ui/tests/it/runs.rs`, `sw_sound/tests/it/lane.rs`.
