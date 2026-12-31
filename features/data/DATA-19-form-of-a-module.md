---
id: DATA-19
title: Form of a module's settings
status: wip
summary: The settings of any module are a form made from the model it gives, for exports, readers and steps alike.
code:
  - crates/ui/sw_module_form/src
tests:
  - crates/ui/sw_module_form/tests/it
  - crates/ui/sw_export_ui/src/settings/tests.rs
related: [FILE-15, DATA-15, DATA-17]
agents:
  inside: the form for the settings of a module in the window
---

- Done: `ModuleForm`: names, units, ranges and docs from the model, a reset per value, a refusal at its row.
- Done: the export window builds its rows from the same parts and keeps its layers.
- Done: a setting that is drawn in a plot has no row; the plot sets it.
- Done: a number has a slider from end to end of its type, or near the module's own value. What is written past it stays.
