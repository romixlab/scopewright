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
  - crates/domain/sw_commands/src/export_programs.rs
  - crates/domain/sw_export_programs/src
  - crates/domain/sw_tree/src/form.rs
  - crates/domain/sw_tree/src/form
  - crates/product/scopewright/src/export_modules
  - crates/foundation/sw_settings/src/exports.rs
  - crates/ui/sw_export_ui/src
  - crates/ui/sw_timeline_ui/src/exporting.rs
  - crates/ui/sw_timeline_ui/src/spectrum/export.rs
tests:
  - crates/domain/sw_export/tests/it/main.rs
  - crates/domain/sw_commands/tests/it/exports.rs
  - crates/domain/sw_commands/tests/it/export_modules.rs
  - crates/domain/sw_tree/tests/it/form.rs
  - crates/product/scopewright/tests/it/export_modules.rs
  - crates/ui/sw_export_ui/src/settings/tests.rs
  - crates/ui/sw_timeline_ui/tests/it/lane_export.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrum_export.rs
related: [TL-291, AI-1, AI-9, FILE-8, FILE-16, FILE-17, CAN-3, GPIO-3]
---

One contract for every export. A format belongs to an export module, which speaks `eventfull_export_api` (CORE-222
there); `sw_export` gives the session's data as tracks of a table, samples, frames or levels. The app has one module of
its own, and commands call a format `module/format`.

- Done: CSV, Excel, tab-separated text, JSON, NPY, WAV, FLAC, VCD, candump, ASC and pcapng. Values stay exact; what a format cannot hold exactly is said before the
  export. A value not recorded is `n/a`, not zero and not an empty cell (`sw_export/src`).
- Done: `session.exports` lists the modules, their formats and what of a track goes into which, shows the first rows,
  gives the table as text and names the files an export would write. It writes the file as a job with progress and cancel; a stopped or failed job leaves no file. A path that
  starts at no root is in the projects folder. An agent's path reaches as far as `agents.write_anywhere` lets it. An agent or
  a script writes a file of the format's extension alone, no part of its path beginning with a dot
  (`sw_commands/src/session/exports.rs`).
- Done: separator, decimal sign, line ends, units, times, digits and provenance are settings groups of the modules. The
  program's settings (`exports.groups`), the project and one export each set fields of them, the later one first.
  Settings of a module that is not here are kept (`sw_export/src/settings.rs`).
- Done: a setting the module refuses is told at its field; one this version does not know is skipped and named.
- Done: the export window: span, format, settings with the layer in force, the first rows, the file, progress. It names
  every file that is there already before one is written over (`sw_export_ui`).
- Done: the window shows the settings of any module from its type: unit, range, default and the layer in force, with an
  error at its field (`sw_tree/src/form.rs`, `sw_export_ui/src/settings`).
- Done: a program in a folder of `modules` adds formats. The Settings window lists the programs and what each asks for;
  none starts before the person allows it there, and no agent, script or command can allow, add or reach one
  (`sw_export_programs/src`, `scopewright/src/export_modules`).
- Done: a program that fails, floods or does not answer within `exports.answer_max` ends its own export only.
- Left: a table of the project as a source of its own (DATA-4).
- Left: how programs are fetched, and an MF4 program beside the app (CORE-233 of eventfull).
- Done: the Spectrum view exports its frequencies and every channel's level. The FFT, window, averaging, span and
  source go along as facts, in Excel on a second sheet. Copy puts the same table on the clipboard
  (`sw_timeline_ui/src/spectrum/export.rs`).
- Done: "Export…" in a lane's menu opens the window with the kinds of export: samples, items, frames, levels. A kind
  that is off says why (`sw_timeline_ui/src/exporting.rs`).
