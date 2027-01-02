---
id: FILE-10
title: A file of another sample type joins a track whole
status: done
summary: "A 32-bit file placed onto a 16-bit track hid the older run behind \"holds samples of another shape\"."
code:
  - crates/domain/sw_sound/src/import/copy.rs
  - crates/domain/sw_sound/src/widen.rs
  - crates/commands/sw_sound_commands/src/reading.rs
  - crates/domain/sw_session/src/file.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/onto.rs
  - crates/tests/sw_commands_tests/tests/it/lanes.rs
  - crates/product/scopewright/tests/it/onto.rs
agents:
  inside: how a track takes samples of another type, told by FILE-4
---

Its spectrogram showed in pieces. Now the file and the track go to the narrowest type that holds both without loss: 16
and 32-bit integers to 32-bit integers, 16-bit integers and 32-bit floats to 32-bit floats, 32-bit integers and floats
to 64-bit floats. No sample loses a bit.

- Done: `sw_sound::Stored::holding` picks the type; the import widens a narrower file exactly, and a copy
  writes a track's earlier runs anew as the wider type (`sw_sound/src/import`, `widen.rs`). The read job writes
  the copies, then puts them in the places of the runs, each over its own span, together with the new run in
  one entry of the history (`sw_sound_commands/src/reading.rs`, `sw_session/src/import.rs`). Undo brings the earlier runs back. Each analysis lane
  computes its part over a copy anew. The bytes of a replaced run stay in the project file.
- Done: `onto_tracks` says per track how the file widens it (`Widening`), and the import dialog shows it under the
  track before the import starts: "the track becomes 32-bit; its 2 earlier runs are rewritten (+4.0 MiB)"
  (`sw_session_ui/src/open/import.rs`). The spill ask counts the copies.
- Tests: `sw_commands_tests/tests/it/onto.rs` (32-bit onto 16-bit, float onto 32-bit, a ranged earlier run, a narrower
  file), `sw_commands_tests/tests/it/lanes.rs` (a spectrogram part per file), `scopewright/tests/it/onto.rs` (the dialog,
  snapshot `import_dialog_widens`).
