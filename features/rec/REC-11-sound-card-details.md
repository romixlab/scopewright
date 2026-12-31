---
id: REC-11
title: Technical details of a sound card
status: done
summary: "A fold holds what an engineer asks of a sound card: block, clock, counters, formats tried, driver and ids."
code:
  - crates/ui/sw_audio_in_ui/src/details.rs
  - crates/ui/sw_audio_in_ui/src/details/graph.rs
tests:
  - crates/ui/sw_audio_in_ui/tests/it/details.rs
related: [REC-9, DEV-20]
agents:
  inside: details in the Record panel for a person
---

- Block: the default, the shortest or an own length.
- Clock: its error, the error of that and whether it is trusted. The fitted rate, residual and graph open from this line.
- Buffer fill, position, the thread and whether it is realtime.
- All eight continuity counters.
- The formats tried, the block lengths, the channel names, and Ask the device again.
- System effects, a clock shared with the speakers, known quirks, and a card held by PipeWire, which is no trouble.
- Driver, USB identity, port, serial number, endpoint id, and the role as "Known as".
- "Use another device as this input…" binds the input to another card. It is offered too when a new card appears while one is missing.
