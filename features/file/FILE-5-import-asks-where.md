---
id: FILE-5
title: Import asks where
status: done
summary: File, Import asks where the picked file goes before it reads it, with the places a drop on a lane offers.
code:
  - crates/commands/sw_sound_commands/src/onto.rs
  - crates/ui/sw_timeline_ui/src/glide.rs
  - crates/ui/sw_session_ui/src/open/reads.rs
  - crates/ui/sw_session_ui/src/open/native.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/onto.rs
  - crates/product/scopewright/tests/it/onto.rs
related: [FILE-4]
agents:
  inside: what the import window asks, told by FILE-4
---

- Done: `session.tapes.onto_tracks(path)` lists the tracks that hold files of the file's kind (sound tracks today),
  each with its end and why it would refuse the file (`sw_sound_commands/src/onto.rs`).
- Done: a modal dialog (vhrd_egui's `ve_theme::Dialog`) asks Onto (each such track, or New track), Start (Append,
  At file time or At time, with a typed time) and Import or Don't import; Escape or a click outside imports
  nothing. A session without such a track imports at once (`sw_session_ui/src/open/import.rs`).
- Done: once an imported file is read, the timeline glides to its run, zooming on a log scale (eventfull TL-60,
  `sw_timeline_ui/src/glide.rs`, `sw_session_ui/src/open/reads.rs`).
- Done: the Audio dialog picks several files, all imported, up to `PICKED_MAX` (64): one answer places all of
  them, or Each file asks about one after the other (`sw_session_ui/src/open/native.rs`, `model.rs`).
  Tests: `sw_commands_tests/tests/it/onto.rs`, `scopewright/tests/it/onto.rs`.
