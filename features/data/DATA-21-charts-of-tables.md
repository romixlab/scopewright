---
id: DATA-21
title: Charts of the sciences from a table
status: wip
summary: A table shows as a fit, a spectrum, a voltammogram or another chart of the sciences that also reads its values.
code:
  - crates/domain/sw_chart_tables
  - crates/ui/sw_plot_ui/src/kind
  - crates/ui/sw_plot_ui/src/others.rs
  - crates/ui/sw_data_ui/src/table/tile.rs
  - crates/ui/sw_data_ui/src/entry.rs
  - crates/commands/sw_charts/src/table_tiles.rs
  - crates/domain/sw_chart_board/src/table.rs
tests:
  - crates/domain/sw_chart_tables/tests/it
  - crates/ui/sw_data_ui/tests/it/kind.rs
  - crates/ui/sw_data_ui/tests/it/entry.rs
  - crates/tests/sw_commands_tests/tests/it/charts.rs
  - crates/tests/sw_commands_tests/tests/it/chart_tiles.rs
related: [AI-43, DATA-4, DATA-5, FILE-15, TL-375]
agents:
  area: charts
  can: Show a table as a fit, a spectrum, a voltammogram or another chart that reads its values.
  reach: [charts.kinds, charts.open, charts.read]
  words: [science, chromatogram, electrochemistry]
---

The kinds are those of vhrd_egui's `ve_chart_doc` for the sciences.

- Done: the menu Chart in a table's tile lists every kind. One that the columns do not fit is off and says what it lacks.
- Done: each role begins with the column that fits it by unit, name and role; settings come from the conditions of the table.
- Done: the inputs stand beside the chart, with the values read from it, their errors and what was assumed.
- Done: the tile saves the chart as the document that `charts.read` and `charts.draw` take. One it cannot read is kept.
- Done: "Other tables" beside the inputs adds tables of the project. Their columns join the menus, so one chart compares runs.
- Done: `charts.open` with `data.table` opens the chart above the rows of that table; `charts.tiles` tells it, `charts.set`
  changes it. A chart that the table lacks is refused with the field at fault.
- Done: a picture of the chart goes out through the export window, without its inputs (FILE-15).
