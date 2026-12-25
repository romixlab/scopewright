---
id: DATA-6
title: Import of tables
status: wip
summary: A CSV file becomes a table. How to read it is guessed with reasons, shown, corrected and then done.
code:
  - crates/domain/sw_import_csv/src
tests:
  - crates/domain/sw_import_csv/tests/it/main.rs
related: [FILE-1, DATA-2]
---

`sw_import_csv` takes bytes in pieces of any size and gives columns of numbers, dates and text, so the import can run in a
process that has no files.

- Done: a guess of separator, decimal comma, comments, head, units, and each column's kind and role, with a reason each.
- Done: a preview under corrected choices, marking each cell that does not fit its column.
- Done: a report of missing cells, of refused ones with their line, and of short and long rows. Lines and columns are bounded.
- Left: UTF-16 and Windows-1252, which are refused by name; a fuzz target; the import window and its job.
