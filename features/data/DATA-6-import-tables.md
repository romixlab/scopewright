---
id: DATA-6
title: Import of tables
status: wip
summary: A CSV file becomes a table. How to read it is guessed with reasons, shown, corrected and then done.
code:
  - crates/domain/sw_import_csv/src
  - crates/domain/sw_data/src/import
  - crates/product/sw_worker/src/import.rs
  - crates/ui/sw_import_ui/src
  - crates/domain/sw_imports/src
  - crates/commands/sw_data_commands/src/import.rs
  - crates/product/scopewright/src/data_import.rs
tests:
  - crates/domain/sw_import_csv/tests/it
  - crates/domain/sw_data/tests/it/import.rs
  - crates/product/sw_worker/tests/it/import.rs
  - crates/ui/sw_import_ui/tests/it
  - fuzz/fuzz_targets/csv.rs
  - crates/domain/sw_imports/tests/it
  - crates/product/scopewright/tests/it/data_import.rs
  - crates/tests/sw_commands_tests/tests/it/data_import.rs
related: [FILE-1, DATA-2]
agents:
  area: data
  can: Import a CSV file or a pasted text as a table, after a preview that can be corrected.
  reach: [data.preview_import, data.import]
  words: [TSV, spreadsheet, separator]
---

`sw_import_csv` takes bytes in pieces of any size and gives columns of numbers, dates and text, so the import can run in a
process that has no files on Linux.

- Done: a guess of encoding, separator, quote, decimal sign, grouped digits, comments, head, units, and each column's kind
  and role. Each says why, how sure it is, and the other reading where two fit: `"1,234" is 1234 with a comma between
  thousands`.
- Done: UTF-8, UTF-16 in both byte orders and Windows-1252. A byte that is no text becomes U+FFFD, and the report counts it.
- Done: digits grouped by a comma, a point, an apostrophe or a space, thin ones too. Digits grouped other than by three
  are refused.
- Done: a column of errors, `Vout_err` or `±`, belongs to the values it names or stands beside. Negative numbers or
  another unit speak against it.
- Done: dates with a clock of 12 or 24 hours, and seconds or milliseconds since 1970 where the column's name says time.
  A date without a zone stays without one unless a person names the clock; the report counts them.
- Done: a preview under corrected choices, marking each cell that does not fit its column.
- Done: a report of missing cells, of refused ones with their line, and of short and long rows.
- Done: bounded memory. A line has at most 1 MiB, a table 4096 columns, a sample 1 MiB, a block of rows 262144 cells.
  How a file is cut into pieces never changes what is read. The fuzz target `csv` looks for both.
- Done: the import runs in a process of its own, on Linux without files or network, and stops at the room the table has.
- Done: the import window shows each guess with its reason; columns, names, units and conditions can be corrected.
- Done: File, Import, Data file… opens the window; the table lands in the project. The import is a job with a stop.
- Done: the dialog takes many files, which then share one window (DATA-15).
- Done: `data.preview_import` and `data.import` read a text as a table, for agents and scripts too.
- Done: an agent has at most 4 imports and previews at once, all who are no person 12. An import ends with its project.
- Left: a file kept as it is, and a text made a track.
- Left: a page takes in files of 32 MiB at most, and shows nothing new meanwhile. It should read in steps.
