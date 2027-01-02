---
id: FILE-15
title: Exports
status: done
summary: What a view shows is written to a file of other programs, exactly, by command and from one window for every view.
code:
  - crates/contracts/sw_exports_api/src
  - crates/contracts/sw_items/src/export.rs
  - crates/domain/sw_export/src
  - crates/domain/sw_export_programs/src/exports.rs
  - crates/commands/sw_commands/src/sending.rs
  - crates/commands/sw_commands/src/export_programs.rs
  - crates/domain/sw_export_programs/src
  - crates/domain/sw_programs/src
  - crates/domain/sw_tree_form/src/lib.rs
  - crates/domain/sw_tree_form/src/hint.rs
  - crates/product/scopewright/src/export_modules
  - crates/foundation/sw_settings/src/exports.rs
  - crates/ui/sw_export_ui/src
  - crates/ui/sw_linked_ui/src/exporting.rs
  - crates/ui/sw_timeline_ui/src/exporting.rs
  - crates/ui/sw_timeline_ui/src/lanes_picture.rs
  - crates/ui/sw_timeline_ui/src/xy/picture.rs
  - crates/ui/sw_spectrum_ui/src/export.rs
tests:
  - crates/domain/sw_export/tests/it/main.rs
  - crates/domain/sw_export/tests/it/datasets.rs
  - crates/tests/sw_commands_tests/tests/it/exports.rs
  - crates/tests/sw_commands_tests/tests/it/exports_tables.rs
  - crates/tests/sw_commands_tests/tests/it/exports_spectrogram.rs
  - crates/tests/sw_commands_tests/tests/it/export_modules.rs
  - crates/domain/sw_tree_form/tests/it/described.rs
  - crates/product/scopewright/tests/it/export_modules.rs
  - crates/ui/sw_export_ui/src/settings/tests.rs
  - crates/ui/sw_timeline_ui/tests/it/lane_export.rs
  - crates/ui/sw_timeline_ui/tests/it/pictures.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrum_export.rs
related: [DATA-4, DATA-20, TL-291, AI-1, AI-33, AI-9, FILE-8, FILE-16, FILE-17, FILE-25, FILE-27, FILE-41, CAN-3, GPIO-3]
agents:
  area: files
  can: Write samples, events, CAN frames, logic levels, spectra or tables to files such as CSV, Excel, JSON, WAV or VCD.
  reach: [session.exports]
  words: [export, FLAC, NPY, candump, pcapng, GTKWave, clipboard]
---

One contract for every export. A format belongs to an export module, which speaks `eventfull_export_api` (CORE-222
there); `sw_export` gives the session's data as tracks of a table, samples, frames or levels. The app has one module of
its own, and commands call a format `module/format`.

- Done: CSV, Excel, tab-separated text, JSON, NPY, WAV, FLAC, VCD, candump, ASC, pcapng, Arrow, MCAP (FILE-27), SigMF and raw IQ. Values stay exact; what a format cannot hold exactly is said before the
  export. A value not recorded is `n/a`, not zero and not an empty cell (`sw_export/src`).
- Done: `session.exports` lists the modules, their formats and what of a track goes into which, shows what the file will be,
  gives the table as text and names the files an export would write. It writes the file as a job with progress and cancel; a stopped or failed job leaves no file. A path that
  starts at no root is in the projects folder. An agent's path reaches as far as `agents.write_anywhere` lets it. An agent or
  a script writes files of the format's extensions alone, as its first file or beside it, no part of its path beginning with a dot
  (`sw_export_programs/src/exports.rs`).
- Done: separator, decimal sign, line ends, units, times, digits and provenance are settings groups of the modules. The
  program's settings (`exports.groups`), the project and one export each set fields of them, the later one first.
  Settings of a module that is not here are kept (`sw_export/src/settings.rs`).
- Done: a setting the module refuses is told at its field; one this version does not know is skipped and named.
- Done: the export window: span, format, settings with the layer in force, the preview, the file, progress. It names
  every file that is there already before one is written over, also one that came after the system's dialog (`sw_export_ui`).
- Done: the window shows the settings of any module from its type: unit, range, default and the layer in force, with an
  error at its field (`sw_tree_form/src/lib.rs`, `sw_export_ui/src/settings`).
- Done: a program in a folder of `modules` adds formats. The Settings window lists the programs and what each asks for;
  none starts before the person allows it there. No command of Scopewright allows, adds or reaches one, so no agent and no
  script can through Scopewright; a program that runs as the person, such as an agent with a terminal, can
  (`sw_programs/src`, `sw_export_programs/src`, `scopewright/src/export_modules`).
- Done: an agent on another PC exports with a program of this PC as an agent here does, with the same questions (AI-32).
- Done: a program that fails, floods or does not answer within `exports.answer_max` ends its own export only.
- Done: a table of the project goes out by the same commands, to CSV, tab-separated text, Excel and JSON; `table_offers` says
  what goes with which. A missing cell is `n/a`, and a text that begins with `=`, `+`, `-` or `@` stays text. The conditions
  of the table go along as facts (`sw_export/src/datasets.rs`).
- Done: a table that a recipe made names the recipe, its settings and its findings with their errors. The findings also go out as
  a table of their own, a row a number (`sw_export/src/datasets`).
- Done: the window opens from the table's tile and from the Data page. The picture is the plot or the chart shown, with what
  the file says of the table (`sw_data_ui/src/entry/exporting.rs`, `sw_export_ui/src/windows.rs`).
- Left: a table as NPY, once the app takes the version of eventfull that writes one (CORE-229 of eventfull).
- Left: how programs are fetched, and an MF4 program beside the app (CORE-233 of eventfull).
- Done: the Spectrum view exports its frequencies and every channel's level. The FFT, window, averaging, span and
  source go along as facts, in Excel on a second sheet. Copy puts the same table on the clipboard
  (`sw_spectrum_ui/src/export.rs`).
- Done: one window for a lane's menu, the Spectrum view and the XY view, opened by "Export…". It lists every kind:
  picture, samples, items, frames, levels, spectrum, spectrogram; a kind that is off says why. The view's own kind is
  chosen first (`sw_linked_ui/src/exporting.rs`, `sw_export_ui/src/kinds.rs`).
- Done: the format starts with what the track is: WAV for a sound, CSV for other samples and items, candump for frames,
  VCD for levels, PNG for a picture. The format last chosen for such a track comes first the next time.
- Done: a spectrogram's lane as data: time by frequency with the level, as stored, with the channel, FFT size and window
  as facts. CSV, tab-separated text, Excel, JSON and NPY; too many rows for Excel is said before the start
  (`sw_export/src/spectrogram.rs`).
- Done: the preview is what the file will be: the first lines of a text format, a table for CSV and Excel, length, rate, size and
  waveform of a sound, shape and first values of an array, a picture small. The format's module says which; a program that
  may open network connections gets no data for a preview (`sw_export/src/preview.rs`).
- Done: the span is the selection, what the timeline shows, all, runs picked from a list, or two times typed. Each fills
  the times, which stay editable. A span with nothing recorded says so (`sw_export_ui/src/span.rs`).
- Done: a picture of one lane or of the whole timeline over any span, at a size and scale of its own, drawn off screen.
