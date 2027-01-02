---
id: DATA-15
title: Readers of files
status: wip
summary: A file is taken in by the reader that knows it, one of the app or a module, after a look at what it holds.
code:
  - crates/domain/sw_readers/src
  - crates/domain/sw_import_csv/src
  - crates/ui/sw_import_ui/src/window/file
  - crates/domain/sw_data/src/import
  - crates/product/sw_worker/src/import.rs
  - crates/domain/sw_imports/src
  - crates/commands/sw_data_commands/src/import.rs
  - crates/product/scopewright/src/data_import.rs
  - crates/product/scopewright/src/data_import
tests:
  - crates/domain/sw_readers/tests/it
  - crates/ui/sw_import_ui/tests/it/file_window.rs
  - crates/ui/sw_import_ui/tests/it/many_window.rs
  - crates/domain/sw_data/tests/it
  - crates/product/sw_worker/tests/it/readers.rs
  - crates/domain/sw_imports/tests/it
  - crates/product/scopewright/tests/it/data_import.rs
related: [DATA-6, DATA-13, DATA-14, FILE-28, FILE-38, FILE-39, FILE-40]
agents:
  area: data
  can: Import many files or a folder at once, after a preview of each file.
  reach: [window]
  words: [batch import, reader]
---

A reader never opens a file: it asks for bytes at an offset, in a process of its own. On Linux that process has no
files and no network; elsewhere its memory and time are limited.

- Done: what a reader offers and what a file holds, as types (`import/opened.rs`).
- Done: the app's own readers run in the worker's program as a module, asked over the same link as a program of the person's.
  The process is confined first, then the link opens over its two pipes. On the web the readers run in place.
- Done: the recordings of a file, whose samples come over the feed of that link, taken in by the app's own readers: sound
  files (FILE-23). A program's recordings are refused with the reason. Of a file with both, the tables are taken in and
  the recordings named. A sound among many files is named, to be imported on its own.
- Done: robot recordings in MCAP (FILE-28), and the signals of simulations in VCD (FILE-38), FST and GHW (FILE-40).
- Done: captures of sigrok and exports of Saleae Logic 2 (FILE-39).
- Done: who takes a file. The first bytes go before the extension, and where two fit the person chooses.
- Done: bytes at an offset, progress, cancel and the limit of the disk. A reader that dies leaves nothing half.
- Done: a program with the network gets a file only once the person chose it, and a look can be stopped.
- Done: only what the look showed is taken in, and all tables of a file are listed together or none.
- Done: the app opens the window for any reader and lists what is taken in. A file changed since the look is refused.
- Done: only the app's own windows give a file to any reader; an agent's import is read by the app's reader of texts.
- Left: "Keep as it is" says that it is not built.
- Done: the window for any reader: its settings as a form, the tables a file holds, what is left out, "Keep as it is".
- Done: CSV as such a reader, with the same guesses, reasons and corrections.
- Done: many files picked at once, or a folder dropped on the Data page, share one window: a list, the settings of each
  reader once, and the preview of the file picked. A folder gives the files right in it that a reader knows; the window
  names what was left out. One import takes at most 1000 files.
- Done: a file that differs from the others, warns or fails is marked with the reason and stops no other. A stop keeps the
  files read by then and says which.
- Done: one step of undo takes the whole import back. Only where its list is larger than an entry of the store may be are
  there more, and the notice says how many.
