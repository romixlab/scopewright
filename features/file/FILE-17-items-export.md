---
id: FILE-17
title: Export items
status: done
summary: Any track of items is written to a file, a row per item with a column per field, as CSV, Excel or JSON.
code:
  - crates/domain/sw_export/src/lane.rs
  - crates/domain/sw_export/src/items.rs
tests:
  - crates/domain/sw_export/tests/it/items.rs
related: [FILE-15, TL-1]
agents:
  inside: the export of events, told by FILE-15
---

- Done: a lane is read as it shows, from every run on it, with the stretches nothing was recorded over (`sw_capture`).
- Done: the table: start, end, flags by name, the item in words and its fields. An item that does not decode keeps its
  times and its bytes (`sw_export/src/items.rs`).
- Done: JSON (CORE-226 of eventfull); its preview is the start of the file (FILE-15).
