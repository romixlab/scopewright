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
  - crates/domain/sw_imports/src
  - crates/domain/sw_commands/src/data_import.rs
  - crates/product/scopewright/src/data_import.rs
tests:
  - crates/domain/sw_readers/tests/it
  - crates/ui/sw_import_ui/tests/it/file_window.rs
  - crates/domain/sw_data/tests/it
  - crates/product/sw_worker/tests/it/readers.rs
  - crates/domain/sw_imports/tests/it
  - crates/product/scopewright/tests/it/data_import.rs
related: [DATA-6, DATA-13, DATA-14]
---

A reader never opens a file: it asks for bytes at an offset, in a process of its own. On Linux that process has no
files and no network; elsewhere its memory and time are limited.

- Done: what a reader offers and what a file holds, as types (`import/opened.rs`).
- Done: who takes a file. The first bytes go before the extension, and where two fit the person chooses.
- Done: bytes at an offset, progress, cancel and the limit of the disk. A reader that dies leaves nothing half.
- Done: a program with the network gets a file only once the person chose it, and a look can be stopped.
- Done: only what the look showed is taken in, and all tables of a file are listed together or none.
- Done: the app opens the window for any reader and lists what is taken in. A file changed since the look is refused.
- Done: only the app's own windows give a file to any reader; an agent's import is read by the app's reader of texts.
- Left: "Keep as it is" says that it is not built.
- Done: the window for any reader: its settings as a form, the tables a file holds, what is left out, "Keep as it is".
- Done: CSV as such a reader, with the same guesses, reasons and corrections.
