---
id: TL-378
title: Graphs of recorded numbers
status: wip
summary: A track of numbers draws as a graph with its unit, a track of structs as a group with a graph per number.
related: [ADC-1, TL-6, TL-320, TL-381]
code:
  - crates/ui/sw_timeline_ui/src/compared.rs
  - crates/ui/sw_timeline_ui/src/ask.rs
  - crates/ui/sw_timeline_ui/src/curves.rs
  - crates/ui/sw_timeline_ui/src/shown/lanes.rs
  - crates/domain/sw_session/src/compare.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/graphs.rs
  - crates/tests/sw_commands_tests/tests/it/adc.rs
agents:
  inside: how tracks of numbers draw; TL-381 tells how to choose the lanes
---

The graphs are the timeline's own (eventfull TRK-9). Only the view splits a struct: the project keeps one track.

- Written, not yet compiled or run: a new project, the demo and a new comparison open with graphs. A project that holds
  a layout opens as it was laid out; its lanes become graphs from their menus, Numbers as.
- Written, not yet compiled or run: a track of plain numbers, as an MCAP or a DBC file has them, is a curve in every project
  whose layout does not say how numbers draw (`curves.rs`). A lane set to Items stays so.
- Written, not yet compiled or run: an entry of a graph's menu, a drag of its head to an agent, a selection on it and a
  link to its track go by the track that holds the numbers. A picture for an agent names the graph.
- A track of a type the app describes itself (I2C, UART, CAN, bursts, the Who track) keeps its own lane.
- Open: a project recorded before and never laid out holds no layout, so it opens with graphs too.
- Open: a graph takes no lane over it, and a track with others drawn over its lane has no graphs.
- What a type holds besides plain numbers, such as enums and options, has lanes too (TL-381).
