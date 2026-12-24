---
id: FILE-15
title: Exports
status: done
summary: What a view shows is written to a file of other programs, exactly, by command and window; the Spectrum is first.
code:
  - crates/contracts/sw_session_api/src/exports.rs
  - crates/contracts/sw_items/src/export.rs
  - crates/domain/sw_export/src
  - crates/domain/sw_commands/src/session/exports.rs
  - crates/ui/sw_export_ui/src
  - crates/ui/sw_timeline_ui/src/exporting.rs
  - crates/ui/sw_timeline_ui/src/spectrum/export.rs
tests:
  - crates/domain/sw_export/tests/it/main.rs
  - crates/domain/sw_commands/tests/it/exports.rs
  - crates/ui/sw_timeline_ui/tests/it/lane_export.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrum_export.rs
related: [TL-291, AI-1, AI-9, FILE-8, FILE-16, FILE-17, CAN-3, GPIO-3]
---

One base for every export. Eventfull's `eventfull_export_base` (CORE-222 there) writes the file; `sw_export` gives the
session's data as typed columns.

- Done: CSV, Excel and tab-separated text. Values stay exact; what a format cannot hold exactly is said before the
  export. A value not recorded is `n/a`, not zero and not an empty cell (`sw_export/src`).
- Done: `session.exports` lists the formats and what of a track goes into which, shows the first rows, gives the table
  as text. It writes the file as a job with progress and cancel; a stopped or failed job leaves no file. A path that
  starts at no root is in the projects folder. An agent's path reaches as far as `agents.write_anywhere` lets it (`sw_commands/src/session/exports.rs`).
- Done: separator, decimal sign, line ends, units, times, digits and provenance have a default in the program's
  settings (`exports.*`). A project keeps its own beside it, which goes first, and one export can differ from both.
- Done: the export window: span, format, settings with the layer in force, the first rows, the file, progress
  (`sw_export_ui`).
- Done: the Spectrum view exports its frequencies and every channel's level. The FFT, window, averaging, span and
  source go along as facts, in Excel on a second sheet. Copy puts the same table on the clipboard
  (`sw_timeline_ui/src/spectrum/export.rs`).
- Done: "Export…" in a lane's menu opens the window with the kinds of export: samples, items, frames, levels. A kind
  that is off says why (`sw_timeline_ui/src/exporting.rs`).
