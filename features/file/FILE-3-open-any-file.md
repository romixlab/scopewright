---
id: FILE-3
title: Open any file
status: done
summary: One command opens any file by its extension, from the Open button, File, Open (Ctrl+O), the palette or a drop on the window.
code:
  - crates/domain/sw_sound_commands/src/file.rs
  - crates/domain/sw_sound_reader/src/start.rs
  - crates/ui/sw_timeline_ui/src/hints.rs
  - crates/ui/sw_session_ui/src/open
  - crates/ui/sw_session_ui/src/open/native.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/files.rs
  - crates/tests/sw_sound_import_testkit/tests/it
  - crates/product/scopewright/tests/it/open.rs
related: [AI-9, FILE-1, NET-1]
---

One command opens a file by its extension; the app opens a file from the Timeline page's Open button, File, Open
(Ctrl+O), the palette, and a drop on the window.

- Done: `session.tapes.open_file(path, at, spill)` opens a project (`.wwt`) as `session.open` does, a sound (`.wav`,
  `.flac`, `.ogg`, `.oga`, `.opus`, and those of FILE-22) as `session.tapes.open_sound` does on the gathering tape, and refuses another
  extension with `NotOpenable`.
  A sound starts at `at`, else at the origination time of its Broadcast WAV `bext` chunk, else now
  (`sw_sound_commands/src/file.rs`, `sw_sound_reader/src/start.rs`). An agent's path stays in the app's folders (AI-9). Contract
  v24. Tests: `sw_commands_tests/tests/it/files.rs`, `sw_sound_import_testkit/tests/it`.
- Done: with no track the Timeline page still draws the ruler, axis and lane area, with the start buttons inside the
  lane area (`sw_timeline_ui/src/hints.rs`). A drop anywhere on the window opens at the time under the pointer on
  the lanes, by its extension, whatever entry a path comes from.
  Tests: `scopewright/tests/it/open.rs`, `pages.rs`.
- Done: File, Open (Ctrl+O), the Timeline page's Open a project button and the palette ask for a project only; File,
  Import has Audio…, Data file…, pcap… (NET-2), and CSV… and Device log…, off
  with the reason until their importer (FILE-1) lands (`sw_session_ui/src/open`, native only: the web build
  has every entry off with the reason).
  Tests: `scopewright/tests/it/open.rs`, `pages.rs`, `sw_session_ui/src/open/native.rs`.
- Done: the Timeline page's Import a file asks for files of any kind, several at once: sounds go where Audio… puts them,
  tables to the import window of the project's data (`sw_session_ui/src/open/any.rs`).
  Tests: `scopewright/tests/it/data_import.rs`.
