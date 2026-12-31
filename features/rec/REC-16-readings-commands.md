---
id: REC-16
title: Levels over the command API
status: done
summary: An agent reads the level of any input, as a stream or once over a time, without recording it.
code:
  - crates/contracts/sw_session_api/src/inputs.rs
  - crates/contracts/sw_session_api/src/readings.rs
  - crates/domain/sw_recording/src/readings.rs
  - crates/domain/sw_recording/src/sources/closed.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/readings.rs
  - crates/ui/sw_record_ui/tests/it/meter.rs
related: [REC-13, REC-15, AI-1]
agents:
  area: record
  can: Read the level of an input without recording it, once or as a stream.
  reach: [session.inputs.reading, session.inputs.readings]
  words: [peak, volume, loudness]
---

- `session.inputs.readings` streams lowest, highest, average, held peak and samples over range per channel. It opens what it needs and closes it at its end.
- `readings` connects a closed sound card once, as the stream starts. A card disconnected later stays closed until somebody asks again.
- `session.inputs.reading` answers once over a time, for an agent that follows no stream.
- An input used by another program is told as held, or refused by `reading`. `readings` takes it over when asked to.
- A stream that ends while its device is there is opened again within a second, and nothing is told meanwhile. The input is told as not read once the device left, or the stream does not open or ends before it gave anything.
- Both count as actuating, as they open a device.
