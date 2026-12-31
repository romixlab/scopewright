---
id: TL-231
title: An idle session followed its clock
status: done
summary: A fresh session's timeline opened in Follow, so the ruler scrolled with the session's clock and the overview strip's window box grew, though nothing recorded.
code:
  - crates/ui/sw_timeline_ui/src/lib.rs
  - crates/ui/sw_timeline_ui/src/drawn.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/idle.rs
agents:
  inside: a bug fixed in how a fresh timeline opens
---

- Done: follow is off at rest and turns on as a recording starts or a sound file plays, off as it stops. The
  overview strip has no run on an empty session, so it draws no box; otherwise the run's end moves only while a run
  is written (`sw_timeline_ui/src/drawn.rs`). The follow button at rest shows the playhead and leaves the window there. The window's head takes
  the session's name (`Commands::session_name`). Tests: `sw_timeline_ui/tests/it/idle.rs`, `sound.rs`.
