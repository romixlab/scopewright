---
id: AI-43
title: Charts by command
status: wip
summary: An agent, a script or the command line draws a chart of numbers for a report and gets the values read from it.
code:
  - crates/contracts/sw_charts_api
  - crates/commands/sw_charts
  - crates/commands/sw_commands/src/charts.rs
  - crates/foundation/sw_guide/guide/charts.md
  - crates/product/scopewright/src/chart_cli.rs
tests:
  - crates/commands/sw_charts/tests/it
  - crates/tests/sw_commands_tests/tests/it/charts.rs
  - crates/product/scopewright/tests/it/chart_cli.rs
related: [AI-9, AI-31, AI-33, DATA-21]
agents:
  area: charts
  can: Draw a chart of numbers as SVG, PDF or PNG and get the values read from it.
  reach: [charts.kinds, charts.describe, charts.draw, charts.read, scopewright chart]
  lacks: A chart in a file takes numbers, CSV files or a table, not a recorded track.
  words: [Bode plot, fit, eye diagram, report]
---

- Done: `charts.kinds` lists the kinds, `charts.describe` tells the fields of one with an example.
- Done: `charts.read` answers with what is read from the numbers (margins, peaks, a fit with errors) and what was assumed.
- Done: `charts.draw` writes an SVG, PDF or PNG. An agent writes in the projects folder; no file is replaced.
- Done: a description names CSV files. They are read as far as the caller reads files (AI-9).
- Done: `scopewright chart` draws the same without the app. It replaces the file given with `-o`, and `--about` tells the kinds.
- Done: the description and its limits are those of vhrd_egui's `ve_chart_doc`; the guide's topic is `charts`.
- Done: `"data":{"table":"data/..."}` reads a table of the project the caller is on (DATA-21).
- Left: a chart of a track with its span and window.
