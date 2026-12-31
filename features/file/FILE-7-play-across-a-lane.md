---
id: FILE-7
title: Play across a lane of files
status: done
summary: Shift+Space plays the files' runs on a lane as one, Space one run at a time.
code:
  - crates/domain/sw_sound/src/lane.rs
  - crates/domain/sw_sound/src/mix.rs
  - crates/ui/sw_timeline_ui/src/play.rs
  - crates/ui/sw_timeline_ui/src/lib.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/runs.rs
  - crates/ui/sw_timeline_ui/tests/it/past_lane.rs
  - crates/tests/sw_sound_import_testkit/tests/it/lane.rs
related: [FILE-19, TL-376]
agents:
  inside: how a lane of several files plays, told by FILE-19
---

Play starts at the cursor, is silent over a gap and goes on into the next file.

- Done: `LaneSound` reads every shown run of a track as one sound at any shape (`sw_sound/src/lane.rs`, `mix.rs`). Where runs
  overlap, the one drawn on top plays. The timeline plays it (`sw_timeline_ui/src/play.rs`).
- Done: the timeline's run reaches the end of the last run, also of a file placed past the session's time. Play from
  a cursor there no longer jumps to 0 (`Commands::runs_end`, `sw_timeline_ui/src/lib.rs`).
  Tests: `sw_timeline_ui/tests/it/runs.rs`, `sw_sound_import_testkit/tests/it/lane.rs`.
- Done: at the end of the lane's last file the timeline's own clock takes over on the same tick, so play goes on to the
  project's end or into the next sound lane; backwards likewise at the first file's start. Play starts again wherever it
  stopped; at the project's end it begins at the start. The view moves to the playhead smoothly when the sound's player
  takes over. The sound device opens as soon as a sound lies ahead. Tests: `sw_timeline_ui/tests/it/past_lane.rs`.
