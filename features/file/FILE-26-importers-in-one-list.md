---
id: FILE-26
title: Importers in one list
status: testing
summary: One list of importers, the app's own and those of modules, makes File, Import, the dialogs' filters, the drops and the API.
code:
  - crates/domain/sw_readers/src/importers.rs
  - crates/domain/sw_step_tries/src/importers.rs
  - crates/domain/sw_modules/src/viewers.rs
  - crates/ui/sw_import_ui/src/window/file/kept.rs
  - crates/contracts/sw_data_api/src/importers.rs
  - crates/domain/sw_imports/src/by_id.rs
  - crates/ui/sw_session_ui/src/open/importers.rs
tests:
  - crates/domain/sw_step_tries/src/importers/tests.rs
  - crates/domain/sw_imports/tests/it/by_id.rs
  - crates/tests/sw_commands_tests/tests/it/data_importers.rs
  - crates/ui/sw_session_ui/src/open/importers/tests.rs
  - crates/product/scopewright/tests/it/import_menu.rs
  - crates/ui/sw_import_ui/tests/it/file_window.rs
related: [FILE-1, FILE-3, FILE-28, FILE-38, FILE-39, DATA-3, DATA-14, DATA-15, AI-1]
agents:
  area: data
  can: List the importers of the app and of its modules, and take a file in with one.
  reach: [data.importers, data.import]
  lacks: A module that has the network gets a file from the person's hand alone.
  words: [import, reader, plugin]
---

An importer has an id that stays, a name, a line of help, the extensions of its files, what it makes (tracks, tables, both, or a kept file)
and where it comes from: the app itself, or a module with its name and version.

- Done: the app's own are the readers of `sw_readers` with one row each in `IMPORTERS`. A new one is a reader and a row.
- Done: File, Import has Any file… first, then the importers that make tracks, then those that make tables; those of modules
  stand last in each part, as "Counts, from Lab…" with the badge "module". A badge names the part: the menu has no headings.
  More than eight importers of modules move to a menu of their own under it, all of them.
- Done: a module that is turned on, off, updated or removed changes the menu at once. Nothing of it runs for that: its declared
  shape is enough. One that waits for the person shows its importers off, with the page of the Settings window that allows it.
- Done: the dialogs' filters and what a drop opens come from the list. A dropped file that the session does not read by
  itself but an importer takes goes to the import window. Where several take a file, that window asks as before.
- Done: an importer picked in the menu is the one the window starts with, unless it says that the file is not its own or has
  the network. The command palette has the same importers in the group `+`.
- Done: `data.importers` lists them for an agent or a script and `data.import` takes a file in with one by its id. Of a module
  that waits only the ids are told, as nobody has read its texts yet.
- Done: names and help of a module are cut to a limit, without control characters, and at most 32 importers of a module count.
- Done: the web build shows those that work there and the others off with the reason.
- Done: what shows a kept file is in the list too. The viewers for pictures (PNG, JPEG), notes and texts declare their files in
  `VIEWERS`; the menu has Picture…, Note… and Text…, and such a file dropped anywhere goes to the import window.
- Done: the import window says what a file becomes, by its first bytes. A file with one way in shows no choice. The choice
  comes back where a reader takes the file too. A WebP, TIFF or GIF is kept, and the window says that it is not drawn. The
  warning stays for a file that nothing reads or shows.
- A module with the network reads a file only from the window: no command gives it one.
- A module makes tables alone so far: the sound its reader may find is not taken in.
