---
id: FILE-8
title: Dialogs open where the last pick was
status: done
summary: File, Open and File, Import open their dialog in the folder of the last pick of their kind, kept over a restart.
code:
  - crates/ui/sw_session_ui/src/open/folders.rs
  - crates/product/scopewright/src/app.rs
tests:
  - crates/product/scopewright/tests/it/open.rs
---

File, Open and File, Import open their dialog in the folder the last pick of their kind came from, projects and sound
files apart, kept over a restart.

- Done: `Folders` is shared by the app's windows and saved in the app's settings (`app.ron`)
  (`sw_session_ui/src/open/folders.rs`, `scopewright/src/app.rs`). Tests: `scopewright/tests/it/open.rs`.
