---
id: DATA-1
title: Data page
status: wip
summary: One page lists everything a project keeps beside its recordings, in folders, from tables and files to scripts and settings.
code:
  - crates/domain/sw_entries
  - crates/commands/sw_data_commands/src/entries.rs
  - crates/ui/sw_data_ui/src/page.rs
  - crates/ui/sw_data_ui/src/entry.rs
  - crates/ui/sw_data_ui/src/inspect
  - crates/ui/sw_data_ui/src/edit.rs
  - crates/ui/sw_data_ui/src/ways
  - crates/commands/sw_commands/src/demo_data.rs
  - crates/product/scopewright/src/data_outside.rs
tests:
  - crates/domain/sw_entries/tests/it
  - crates/ui/sw_data_ui/tests/it/page.rs
  - crates/ui/sw_data_ui/tests/it/entry.rs
  - crates/ui/sw_data_ui/tests/it/inspect.rs
  - crates/ui/sw_data_ui/tests/it/edit.rs
  - crates/ui/sw_data_ui/tests/it/menu.rs
  - crates/ui/sw_data_ui/tests/it/ways.rs
  - crates/product/scopewright/tests/it/data_outside.rs
  - crates/product/scopewright/tests/it/example_data.rs
  - crates/product/scopewright/tests/it/inspector.rs
related: [PLAT-12, PLAT-2]
agents:
  area: data
  can: List, search, rename and remove the tables, files, scripts and settings of a project; take back an older version.
  reach: [data.list, data.describe, data.set, data.remove, data.versions, data.go_back]
  lacks: No command searches the text inside files.
  words: [Data page, folder, entry]
---

The page has a bar over a list and a middle; the window's Inspector shows the details of the entry picked. The list shows This project or This PC, with a
search field, in groups: Tables, Pictures, Files, Scripts, Notes and Settings, each with its count and its own "+". It can also
be grouped by folder or by maker, and sorted by name, time or size. A line names what a person must know of an entry: stale,
being written, ended early, damaged, from outside. The arrows, Home, End and Enter work in the list. A click with Ctrl or Shift
picks several entries, and "Run a step" takes all the tables picked (DATA-17). A right click on a line
offers all that can be done with it, or with all that are picked where it is one of them.

An empty project shows the same page, with a table's tile in outline and four starts in the middle. An action whose part is
missing stays in sight, off, and says why.

The project's tables, grids and scripts are listed as they are written, with rows, size and maker; no row is read for it.
A search looks through paths, column names, units, conditions and notes. A damaged entry says why and the others stay. New,
a double click or Enter opens a script beside the list; a table opens as its plot over its rows, a grid as its map. The tile
keeps the path: it takes in new rows, and shows what took the entry's place. Import takes a file in as a table (DATA-6), and the
page picks it. A file opens in its viewer; the address of a link in a note is shown and never opened. New makes a table or a
note from what is typed in; a table is saved whole, in one call. An entry is renamed, moved into a folder by a / in its name, given a note or removed, each undone
in one step. The form for that comes into sight with the cursor in its first field, however far the details are scrolled. A
folder is there while an entry lies in it.

A file dropped on the page opens its import window, a folder the one for the files in it. Several files wait on one card: keep
them all as they are, import them together, look at each, or leave them out. Ctrl+V or Paste takes in a table or a text, a picture, or files copied in a file manager. What is larger than
`data.ask_above`, or leaves less than `data.keep_free`, is asked for with its size and what is left. A browser page takes in
pasted text and picked files only. A project, a sound or a bug report dropped there opens as on any page.

The details of the entry picked are its facts and actions, its conditions, its columns with unit and range, where it came from,
its versions and its note. A version before the current one has Go back, a new change that undo takes back. The ranges are read once: a table that
grows is read on from where the last look ended. An imported table names its file.

The Inspector shows the details where the window has one (PLAT-2). A page in an OS window of its own keeps a place for them at
its right, or below where it is narrow. A pick leaves a closed Inspector closed. A form, a copy, a refusal and an entry that does
not read open it, and so does "Show the details" in the menu of a line. With an entry picked, Tab goes from the list to the
details and Shift+Tab or Escape back; the arrows, Home, End, Enter and Ctrl+V work there too. Each entry keeps the place it was
scrolled to.

The page takes the place of the planned Library page.
