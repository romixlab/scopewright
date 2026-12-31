---
id: LA-2
title: Streaming logic lines
status: planned
summary: The channels of an analyzer recorded without an end, until stopped.
code:
  - crates/domain/sw_logic_commands/src/stream.rs
related: [LA-1]
---

- Raw samples and transitions of a stream become the same lanes as a capture.
- A lost piece of a stream is a gap, never a held level.
- Stop ends the stream; the recording keeps its rate and channels.
