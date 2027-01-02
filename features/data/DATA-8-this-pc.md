---
id: DATA-8
title: This PC
status: wip
summary: Things kept on this PC, outside any project, can be used in every project and copied into one.
code:
  - crates/domain/sw_places
  - crates/commands/sw_data_commands/src/places/mod.rs
  - crates/commands/sw_scripts/src/taken.rs
  - crates/ui/sw_data_ui/src/edit/places.rs
  - crates/ui/sw_data_ui/src/entry.rs
tests:
  - crates/domain/sw_places/tests/it/main.rs
  - crates/tests/sw_commands_tests/tests/it/data_places.rs
  - crates/ui/sw_data_ui/tests/it/places.rs
  - crates/ui/sw_data_ui/tests/it/entry.rs
related: [PLAT-12, SCR-1]
agents:
  area: data
  can: Keep files, tables and scripts on this PC for every project, and attach folders to read.
  reach: [data.places, data.keep_on_pc, data.take_from_pc, data.attach, data.detach]
  lacks: Only the person renames or removes what this PC keeps.
  words: [library, shared, reuse]
---

This PC keeps files, tables, grids and scripts in the app's folder `library`. A folder or the data of another project is
attached under a name; it is only read. `data.places` lists all of them, and the reads of `data` take each as a place.

- `data.keep_on_pc` copies entries of the project to this PC, `data.take_from_pc` copies those of a place into the project.
  Each is a job. One of the same name stays unless the call says `replace`.
- An entry taken in is one undo step; the limits of a table are one more.
- A script taken in gets no rights: it asks as one that came with a project.
- An agent reads what is attached, but not where it lies. A folder that holds what the app keeps for itself is refused.
- The page attaches a place, lets go of it, and copies both ways. A place whose drive is not here stays listed.
- Files in `library/files/i2c` are not written: what lies there is sent to devices.
- An entry of another place opens in a tile as one of the project does: read from there, its charts out of reach of commands.
- `data.rename_on_pc` and `data.remove_on_pc` change what this PC keeps. Undo takes neither back, so the page asks before it
  removes, and the gate refuses both to everyone but a person.
- Missing: the note of an entry of this PC.
