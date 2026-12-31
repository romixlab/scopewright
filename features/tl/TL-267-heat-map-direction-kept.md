---
id: TL-267
title: Heat map direction kept
status: done
summary: A project opened again draws a heat map with its low end on top as it was made.
code:
  - crates/domain/sw_jobs/src/heat_map.rs
  - crates/domain/sw_demo/src/scene/can.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/heat_map.rs
agents:
  inside: a bug fixed in how a heat map is saved
---

- Done: eventfull's histogram settings keep `low_end_on_top` with the run (its AX-34), read back into the wire
  settings (`sw_jobs/src/heat_map.rs`); the demo's heat map sets it in its settings (`sw_demo/src/scene/can.rs`).
- Tests: `sw_commands_tests/tests/it/heat_map.rs` (`a_saved_project_opens_with_its_heat_maps_drawn_as_made`).
