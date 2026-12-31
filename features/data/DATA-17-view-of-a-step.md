---
id: DATA-17
title: View of a step
status: wip
summary: A step is tried on one table or several, with input, what it takes away, result and rest in one plot, following a slider.
code:
  - crates/ui/sw_step_ui/src
tests:
  - crates/ui/sw_step_ui/src
  - crates/ui/sw_step_ui/tests/it/step.rs
  - crates/ui/sw_step_ui/tests/it/step_tile.rs
  - crates/ui/sw_data_ui/tests/it/entry.rs
  - crates/ui/sw_data_ui/tests/it/page.rs
related: [DATA-5, DATA-16, DATA-18, DATA-19, DATA-20]
agents:
  inside: the tile that tries the steps DATA-16 tells
---

- Done: the settings as a form beside the plot of the table, with notes at the step.
- Done: a run off the UI thread, with progress and a stop. A newer setting takes the place of the run before.
- Done: "Run a step" at a table of the project opens it in a tile. The tile lists the steps of every module in use.
- Done: the menu Steps at an open table lists them too, under the name of each module, and opens the one chosen.
- Done: the result is kept in the project under a name, as that of a recipe of one step, with a progress and a stop.
- Done: the name offered for a result follows the first table. A typed one stays.
- The layout keeps the table and never the step: no program runs by itself after a restart.
- Done: several tables picked on the Data page go into one tile. A step that does not take that many is off, with the reason.
- Done: the same tables can have a recipe run on each instead (DATA-20).
- Done: the tile lists the tables of each input. One is added from the project or taken out, and columns are proposed for each.
- Done: a table that does not fit is named with its reason, and the others stay. A kept result names every table it read.
- The layout keeps the tables. One of an older version, with one table, opens as before.
- A module with the network gets no other tables than those it was chosen for. Once one of them changes, the step closes.
