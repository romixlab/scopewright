---
id: TL-264
title: ID heat map
status: done
summary: Events per key bin per time window, such as CAN frames per ID, as a heat-map lane.
code:
  - crates/domain/sw_jobs/src/heat_map.rs
  - crates/contracts/sw_analyses_api/src/heat_map.rs
  - crates/ui/sw_timeline_ui/src/analyse.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/heat_map.rs
  - crates/tests/sw_commands_tests/tests/it/made/fields.rs
agents:
  area: analyse
  can: Count events per value of a field and window of time, as a heat map.
  reach: [session.analyses.start#HeatMap, capture.fields]
  lacks: "The menu of a lane starts none: only the command does."
  words: [frames per ID, density]
---

- Done: `session.analyses.start` counts an events track per bin of a numeric field and per window as a job with
  eventfull's histogram producer (its AX-34): a grid track the timeline draws as a heat-map lane, labelled as the
  settings say. Bins are an origin, a width and a count at a power of ten. A track takes several heat maps, a lane
  each; `session.analyses.list` lists them, also those of a saved project opened again, and `session.analyses.drop`
  drops them (`sw_jobs/src/heat_map.rs`, `sw_jobs/src/producer/heat_map.rs`, `sw_analyses_api/src/heat_map.rs`).
- Done: an events lane's menu shows Analyse ▸ Heat map, off, saying that the command sets field and bins; the heat
  map's lane menu says what it counts, computes waiting runs and removes it (`sw_timeline_ui/src/analyse.rs`).
- Done: the field takes the name `capture.items` shows, as well as its path; `capture.fields` lists the fields
  a track has, and a refusal names them (`sw_commands_tests/tests/it/made/fields.rs`).
- Tests: `sw_commands_tests/tests/it/heat_map.rs`.
