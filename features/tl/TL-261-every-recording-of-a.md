---
id: TL-261
title: Every recording of a stream draws
status: done
summary: A stream recorded twice in one session draws every recording, not only the first.
code:
  - crates/domain/sw_session/src/tapes.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/record.rs
agents:
  inside: every recording of a stream draws, as anyone expects
---

Every recording of a stream draws (bug, fixed): a stream recorded twice in one session drew only its first recording,
since no recording showed over its track. A stopped recording now shows over its tracks from its start to the stop
(`sw_session/src/tapes.rs` `stop_recording`). Test: `sw_commands_tests/tests/it/record.rs`.
