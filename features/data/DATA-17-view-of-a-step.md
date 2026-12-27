---
id: DATA-17
title: View of a step
status: wip
summary: A step is tried on a table, with input, what it takes away, result and rest in one plot, following a slider.
code:
  - crates/ui/sw_data_ui/src/step
tests:
  - crates/ui/sw_data_ui/src/step
  - crates/ui/sw_data_ui/tests/it/step.rs
  - crates/ui/sw_data_ui/tests/it/step_tile.rs
  - crates/ui/sw_data_ui/tests/it/entry.rs
related: [DATA-5, DATA-16, DATA-18, DATA-19, DATA-20]
---

- Done: the settings as a form beside the plot of the table, with notes at the step.
- Done: a run off the UI thread, with progress and a stop. A newer setting takes the place of the run before.
- Done: "Run a step" at a table of the project opens it in a tile. The tile lists the steps of every module in use.
- Done: the menu Steps at an open table lists them too, under the name of each module, and opens the one chosen.
- Done: the result is kept in the project under a name, as that of a recipe of one step, with a progress and a stop.
- The layout keeps the table and never the step: no program runs by itself after a restart.
- A module with the network gets no other table than the one it was chosen for.
- Left: a step that takes two tables or more can't run here.
