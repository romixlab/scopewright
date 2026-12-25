---
id: DATA-4
title: Tables
status: wip
summary: A table shows its rows, units and conditions, however long it is, while it grows too.
code:
  - crates/ui/sw_data_ui/src/table
  - crates/ui/sw_data_ui/src/picked.rs
tests:
  - crates/ui/sw_data_ui/tests/it/table.rs
related: [DATA-5]
---

- Done: rows are read as they are scrolled to, followed while the table grows, picked and copied.
- Done: the rows picked are shared with the plot and the map of the table.
- Left: the page opens it, once the project's store answers the commands of the area `data`.
