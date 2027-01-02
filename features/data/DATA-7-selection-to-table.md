---
id: DATA-7
title: Selection to table
status: done
summary: A span of a track becomes a table that names its source, and its rows lead back to the timeline.
code:
  - crates/domain/sw_derived/src
  - crates/domain/sw_data/src/derive.rs
  - crates/commands/sw_data_commands/src/derive.rs
  - crates/ui/sw_timeline_ui/src/to_table.rs
  - crates/ui/sw_data_ui/src/moment.rs
  - crates/ui/sw_data_ui/src/inspect
tests:
  - crates/domain/sw_data/tests/it/derive.rs
  - crates/tests/sw_commands_tests/tests/it/data_derive.rs
  - crates/ui/sw_timeline_ui/tests/it/to_table.rs
  - crates/ui/sw_data_ui/tests/it/entry.rs
  - crates/ui/sw_data_ui/tests/it/inspect.rs
related: [FILE-16]
agents:
  area: data
  can: "Make a table from a span of a track: its events, samples, a histogram or a spectrum."
  reach: [data.derive]
  words: [selection, extract]
---

A right-click on a selection of the timeline offers "Make a table": the events or the samples of the span, a histogram, or a
spectrum. `data.derive` does the same for agents and scripts, as a job.

- The rows are those an export of the track writes. The time column keeps its clock, so rows name the same moments after the
  project is opened again.
- A row picked moves the cursor of the timeline to its moment; several rows select the stretch from the first to the last.
  The timeline is not brought to the front.
- The Data page shows the span of the table, and a button selects it on the timeline.
- A table is stale once its track shows another recording. "Make it again" uses the same settings, and the old one stays as an
  older version.
- A histogram from the menu has 100 bins, and a spectrum 4096 samples in a Hann window. `data.derive` takes other numbers.
- The timeline of a web page has no such menu.
