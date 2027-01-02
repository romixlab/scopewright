---
id: DATA-4
title: Tables
status: wip
summary: A table shows its rows, units and conditions, however long it is, while it grows too.
code:
  - crates/domain/sw_data/src/tables
  - crates/commands/sw_data_commands/src/tables.rs
  - crates/ui/sw_data_ui/src/table
  - crates/ui/sw_plot_ui/src/picked.rs
  - crates/ui/sw_data_ui/src/entry/exporting.rs
  - crates/domain/sw_export/src/datasets.rs
tests:
  - crates/domain/sw_data/tests/it/tables.rs
  - crates/tests/sw_commands_tests/tests/it/data_tables.rs
  - crates/ui/sw_data_ui/tests/it/table.rs
  - crates/ui/sw_data_ui/tests/it/entry.rs
  - crates/domain/sw_export/tests/it/datasets.rs
related: [DATA-5, FILE-15]
agents:
  area: data
  can: Make tables and grids with units and conditions, fill them, and read their rows and cells.
  reach: [data.create, data.append, data.create_whole, data.rows, data.cells]
  words: [results, measurement, columns]
---

- Done: rows are read as they are scrolled to, followed while the table grows, picked and copied.
- Done: the rows picked are shared with the plot and the map of the table.
- Done: `data.create`, `append` and `finish` make tables and grids in the project; `rows` and `cells` read them.
- Done: `data.create_whole` makes one with all its cells in one call, or nothing at all.
- Done: the grids being filled in one project hold at most 256 MiB of cells together; a call past that says to finish one.
- A table is listed while it grows; a grid is listed once it is whole. One whose caller leaves ends early.
- Done: a table of the project opens in a tile from the Data page (DATA-1).
- Done: "Export…" in the tile and on the Data page opens the export window on the table: its data, its findings or a picture
  of its plot (FILE-15). A table of this PC or of an attached project goes out as a picture alone.
  A web page writes no files: there the button is off and says so.
- Done: three buttons, never off, show the chart and the rows, the chart alone or the rows alone.
- Done: a layout keeps the plot chosen in a tile (DATA-5).
- Left: tables of this PC and of attached projects are not read yet.
