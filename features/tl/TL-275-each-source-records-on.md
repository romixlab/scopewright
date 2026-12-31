---
id: TL-275
title: Each source records on its own
status: done
summary: In the Record panel a source starts or stops while others record; picking what to record is no longer one set fixed at Record.
code:
  - crates/domain/sw_session/src/record.rs
  - crates/domain/sw_recording/src/record/mod.rs
  - crates/domain/sw_recording/src/stop.rs
  - crates/domain/sw_recording/src/record/refused.rs
  - crates/domain/sw_session_host/src/recorders.rs
  - crates/ui/sw_record_ui/src/row.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/record.rs
  - crates/tests/sw_commands_tests/tests/it/refused.rs
  - crates/ui/sw_record_ui/tests/it/list.rs
agents:
  inside: TL-5 tells that each source starts and stops on its own
---

- Done: `capture.record` while a run records adds its sources to that run, each on a track of its own; a source
  recorded already is left as it is. `capture.stop` takes the sources to stop, `None` for all; the run ends with
  its last source. While a source records, its track shows open from where it joined; once it stops, up to the
  stop, so a reader tells the gap between two stretches of one run from a recording. `capture.recorded` lists the
  sources recording now. A recorder per stream (`sw_session/src/record.rs`, `sw_recording/src/record/mod.rs`); a session's claims on
  streams go per start and are let go per stop (`sw_session_host/src/recorders.rs`).
- Done: while a recording runs, each input's round button starts or stops that input alone, and Stop ends every one
  (REC-1).
- Done: a source that does not open is left out of the recording and let go for other sessions; the answer of
  `capture.record` names it with a typed reason. A start whose sources were all refused is an error and leaves no tape.
- Tests: `sw_commands_tests/tests/it/record.rs`, `sw_record_ui/tests/it/list.rs`, `sw_session_host/src/recorders.rs`.
