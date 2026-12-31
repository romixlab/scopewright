---
id: PLAT-19
title: Session time across starts
status: done
summary: Each session records on its own clock anchored to UTC, so an opened project places earlier sessions' tapes by their wall time.
code:
  - crates/domain/sw_session_clock/src/lib.rs
  - crates/domain/sw_session/src/stored.rs
  - crates/domain/sw_session_host/src/clock.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/clocks.rs
  - crates/tests/sw_commands_tests/tests/fixtures/project-0.22.wwt
  - crates/domain/sw_capture/tests/it/main.rs
agents:
  inside: how an opened project places recordings of earlier days
---

Each session records on a clock of its own, keyed by the session's record, and anchors its tick 0 to UTC: every run
carries the map, and the project keeps it as a map segment. An opened project places the tapes, acts and comments of
earlier sessions on the new session's clock through those anchors, so tapes of different days lie apart by their wall
time. Code: `sw_session_clock/src/lib.rs` (`SessionClock`, `Placement`), `sw_session/src/stored.rs`,
`sw_session_host/src/clock.rs` (`wall_zero`).

- A project saved before has its runs on the old shared host clock and no anchor. Its anchor is estimated once
  from the file's time, as when its last run ended, and kept in the project. `TapeInfo.estimated` and the lane's
  note say so (`sw_timeline_ui`, `estimated_note`).
- Tests: `sw_commands_tests/tests/it/clocks.rs` with a project file 0.22 wrote (`tests/fixtures/project-0.22.wwt`),
  `sw_capture/tests/it/main.rs`.
