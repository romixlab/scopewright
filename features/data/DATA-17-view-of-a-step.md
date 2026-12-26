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
related: [DATA-5, DATA-16, DATA-18, DATA-19]
---

- Done: the settings as a form beside the plot of the table, with notes at the step.
- Done: a run off the UI thread, with progress and a stop. A newer setting takes the place of the run before.
- Left: the app opens the view at a table, and keeps what a step made.
- Left: a step that takes two tables or more can't run here.
