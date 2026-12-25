---
id: REC-16
title: Levels over the command API
status: done
summary: An agent reads the level of any input, as a stream or once over a time, without recording it.
code:
  - crates/contracts/sw_session_api/src/inputs.rs
  - crates/contracts/sw_session_api/src/readings.rs
  - crates/domain/sw_commands/src/session/readings.rs
  - crates/domain/sw_commands/src/sources/closed.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/readings.rs
related: [REC-13, REC-15, AI-1]
---

- `session.inputs.readings` streams lowest, highest, average, held peak and samples over range per channel. It opens what it needs and closes it at its end.
- `readings` connects a closed sound card once, as the stream starts. A card disconnected later stays closed until somebody asks again.
- `session.inputs.reading` answers once over a time, for an agent that follows no stream.
- An input used by another program is told as held, or refused by `reading`. `readings` takes it over when asked to.
- Both count as actuating, as they open a device.
