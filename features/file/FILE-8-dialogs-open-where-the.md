---
id: FILE-8
title: Dialogs open where the last pick was
status: done
summary: File, Open and File, Import open their dialog in the folder of the last pick of their kind, kept over a restart.
code:
  - crates/ui/sw_session_ui/src/open/folders.rs
  - crates/ui/sw_panels/src/dialog.rs
  - crates/product/scopewright/src/app.rs
tests:
  - crates/product/scopewright/tests/it/open.rs
agents:
  inside: in which folder a dialog opens
---

File, Open and File, Import open their dialog in the folder the last pick of their kind came from, projects and sound
files apart, kept over a restart.

- Done: `Folders` is shared by the app's windows and saved in the app's settings (`app.ron`)
  (`sw_session_ui/src/open/folders.rs`, `scopewright/src/app.rs`). Tests: `scopewright/tests/it/open.rs`.
- Done: where the folder is gone, each dialog that opens or saves a file opens in the nearest folder above that is there
  (`sw_panels/src/dialog.rs`, with its tests). A dialog that did not open is told. rfd answers for it as for one that was closed,
  so an answer without a file within 250 ms counts as not opened; a dialog that fails later still says nothing.
