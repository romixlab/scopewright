---
id: LA-1
title: Capture of logic lines
status: wip
summary: A device with a logic analyzer captures chosen channels at a rate, depth and trigger; they become named digital lanes.
code:
  - crates/contracts/sw_items/src/logic.rs
  - crates/contracts/sw_session_api/src/logic.rs
  - crates/domain/sw_logic/src
  - crates/commands/sw_logic_commands/src
tests:
  - crates/domain/sw_logic/tests/it/main.rs
  - crates/tests/sw_commands_tests/tests/it/logic.rs
  - fuzz/fuzz_targets/logic_chunks.rs
related: [FILE-39, LA-2, LA-3, LA-4, SPI-1]
agents:
  area: buses
  can: Capture channels of a logic analyzer at a rate, depth and trigger as digital lanes.
  reach: [session.logic.analyzers, session.logic.capabilities, session.logic.capture, layouts.open_widget#logic-analyzer]
  words: [logic, digital, trigger, threshold]
---

`session.logic` lists the analyzers, tells what one can do and captures. A capture is a job: armed, triggered, reading out with its progress, cancelled.

- Channels, rate, samples, samples before the trigger, trigger and threshold are asked for. The recording keeps what was
  asked and what the device set.
- An analyzer takes one capture at a time; settings it cannot do are refused before a job starts.
- Sample k lies at the time of the first sample plus k divided by the rate the
  device set.
- The place of the trigger is marked on the lane "Capture".
- The levels are one bank of signals, which holds where each channel changes. Captures of an older version, which hold each
  sample, read as before and lie on a lane of their own.
- The digital channels of captures read from files are such a bank too (FILE-39).
- Undo takes a capture back.
- A capture whose lanes would be too large is refused with its size and the limit.
