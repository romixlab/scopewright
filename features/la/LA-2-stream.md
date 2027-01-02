---
id: LA-2
title: Streaming logic lines
status: wip
summary: The channels of an analyzer recorded without an end, until stopped.
code:
  - crates/contracts/sw_session_api/src/logic.rs
  - crates/domain/sw_logic/src/stream
  - crates/commands/sw_logic_commands/src/stream.rs
tests:
  - crates/domain/sw_logic/tests/it/corpus_stream.rs
  - crates/tests/sw_commands_tests/tests/it/logic_stream.rs
  - fuzz/fuzz_targets/logic_stream.rs
related: [LA-1]
agents:
  area: buses
  can: Record the channels of a logic analyzer without an end, until the job is cancelled.
  reach: [session.logic.stream, session.jobs.cancel]
  words: [stream, continuous]
---

`session.logic.stream` opens the stream of an analyzer and answers with a job. The lane shows while it grows. Stopping the
job closes the stream, and the recording stays.

- Raw samples and transitions of a stream become the same lane and marks as a capture of the same channels.
- The lane is a bank of signals: it holds the changes, and quiet channels take next to no room.
- A lost piece of a stream is a gap, never a held level. The time after it is right again.
- A sample is written once every channel is known up to it. A channel too far behind ends the recording.
- An analyzer takes one stream or capture at a time.
- More than 200 million levels a second, all channels together, are refused with the highest rate for the channels.
- The recording ends by itself, and its mark and its job say why, when the device leaves or restarts, when a chunk does not
  follow the one before it, and when less than 1 GiB is free on the disk.
