---
id: DATA-2
title: Files in a project
status: wip
summary: Any file can be added to a project, kept byte for byte, and taken out again.
code:
  - crates/domain/sw_data/src/files.rs
  - crates/domain/sw_data/src/disk.rs
  - crates/domain/sw_data/src/edit.rs
  - crates/domain/sw_data/src/seen.rs
  - crates/domain/sw_data/src/outside.rs
  - crates/domain/sw_imports/src/keep.rs
  - crates/commands/sw_data_commands/src/files.rs
tests:
  - crates/domain/sw_data/tests/it/files.rs
  - crates/domain/sw_data/tests/it/outside.rs
  - crates/tests/sw_commands_tests/tests/it/data_files.rs
related: [FILE-1]
agents:
  area: data
  can: Put any file into a project, read it in parts, and write it out again.
  reach: [data.put_file, data.read_file, data.take_out]
  words: [attach, attachment, document]
---

- Done: `data.put_file` puts a file in part by part; `read_file` reads it by bytes or lines.
- Done: `set` moves an entry or a folder, `remove` removes them, each undone in one step.
- Done: `take_out` writes files to disk as a job; one there stays unless the call says `replace`.
- Done: each part of a file says the same for `replace`; one connection puts in 8 files at once, and others never keep a person out.
- Done: files taken out leave `data.keep_free` on their drive for an agent, must fit for a person, and are an act once written.
- Done: `open_outside` opens a read-only copy in another program, for the person alone, never a program or script.
- Done: `data.import` and the import window keep any file as it is, as a job.
- Done: the page keeps a file, takes one out and opens one outside; files are kept on this PC (DATA-8).
- Done: several files dropped at once are kept one after the other; a large one is asked for first (DATA-1).
- Left: files dropped on a browser page; tables, grids and scripts taken out, notes on files.
