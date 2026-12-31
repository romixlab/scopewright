---
id: TL-266
title: Heat map low end on top
status: done
summary: A heat map's settings say whether its lane draws the lowest bin on top, as a list of identifiers reads.
code:
  - crates/ui/sw_timeline_ui/src/lib.rs
  - crates/ui/sw_timeline_ui/src/analyse.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/demo.rs
  - crates/ui/sw_timeline_ui/tests/it/heat_map.rs
agents:
  inside: a setting of the heat map, which TL-264 tells
---

- Done: `HeatMapSettings::low_end_on_top` (eventfull's TL-270); the timeline sets the lane's axis falling as it first
  shows, and its menu turns it after that (`sw_timeline_ui/src/lib.rs`, `analyse.rs`). The demo project's ID heat map
  sets it.
- Tests: `sw_commands_tests/tests/it/demo.rs`, `sw_timeline_ui/tests/it/heat_map.rs`.
