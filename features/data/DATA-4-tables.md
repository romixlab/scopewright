---
id: DATA-4
title: Tables
status: wip
summary: A table shows its rows, units and conditions, however long it is, while it grows too.
code:
  - crates/domain/sw_data/src/tables
  - crates/domain/sw_commands/src/data_tables.rs
  - crates/ui/sw_data_ui/src/table
  - crates/ui/sw_data_ui/src/picked.rs
tests:
  - crates/domain/sw_data/tests/it/tables.rs
  - crates/tests/sw_commands_tests/tests/it/data_tables.rs
  - crates/ui/sw_data_ui/tests/it/table.rs
related: [DATA-5]
---

- Done: rows are read as they are scrolled to, followed while the table grows, picked and copied.
- Done: the rows picked are shared with the plot and the map of the table.
- Done: `data.create`, `append` and `finish` make tables and grids in the project; `rows` and `cells` read them.
- A table is listed while it grows; a grid is listed once it is whole. One whose caller leaves ends early.
- Done: a table of the project opens in a tile from the Data page (DATA-1).
- Left: a layout keeps the plot chosen in a tile; tables of this PC and of attached projects are not read yet.
