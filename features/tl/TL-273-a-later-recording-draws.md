---
id: TL-273
title: A later recording draws live
status: done
summary: A stream recorded a second time in one session draws while it records, not only as a whole chunk at Stop.
code:
  - crates/domain/sw_session/src/record.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/record.rs
related: [TL-261, TL-275]
agents:
  inside: a bug fixed in how a second recording draws
---

A bug, fixed: a stream recorded a second time in one session drew nothing while it recorded, then its whole chunk at
Stop. The timeline reads a track's own run only where no put shows the track, and
TL-261's put of the first recording showed it. TL-275's open put per track shows a stream's run from where it joined
while it records; its stop bounds it (`sw_session/src/record.rs` `write`, `show_ended`).

- Tests: `sw_commands_tests/tests/it/record.rs` (`a_later_recording_shows_on_its_track_while_it_records`).
