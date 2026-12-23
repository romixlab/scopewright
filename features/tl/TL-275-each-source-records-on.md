---
id: TL-275
title: Each source records on its own
status: done
summary: In the Sources tool a source starts or stops while others record; picking what to record is no longer one set fixed at Record.
code:
  - crates/domain/sw_session/src/record.rs
  - crates/domain/sw_commands/src/record/mod.rs
  - crates/domain/sw_session_host/src/recorders.rs
  - crates/ui/sw_session_ui/src/lib.rs
  - crates/ui/sw_session_ui/src/tree.rs
  - crates/domain/sw_audio_in/src/act.rs
tests:
  - crates/domain/sw_commands/tests/it/record.rs
  - crates/ui/sw_session_ui/tests/it/record.rs
---

- Done: `capture.record` while a run records adds its sources to that run, each on a track of its own; a source
  recorded already is left as it is. `capture.stop` takes the sources to stop, `None` for all; the run ends with
  its last source. While a source records, its track shows open from where it joined; once it stops, up to the
  stop, so a reader tells the gap between two stretches of one run from a recording. `capture.recorded` lists the
  sources recording now. A recorder per stream (`sw_session/src/record.rs`, `sw_commands/src/record/mod.rs`); a session's claims on
  streams go per start and are let go per stop (`sw_session_host/src/recorders.rs`).
- Done: while a recording runs, a tick in the Sources tree starts its source and an untick stops it; a device's tick
  does so for all its sources, and Stop ends every source (`sw_session_ui/src/tree.rs`). The audio input panel's
  Stop stops its card alone (`sw_audio_in/src/act.rs`).
- Done: once a recording stops, what it recorded stays picked, wherever it was started or stopped, so Record is ready
  for the next one (`SourcesPanel::poll` in `sw_session_ui/src/lib.rs`).
- Tests: `sw_commands/tests/it/record.rs`, `sw_session_ui/tests/it/record.rs`, `sw_session_host/src/recorders.rs`.
