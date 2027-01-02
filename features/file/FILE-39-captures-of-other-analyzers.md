---
id: FILE-39
title: Captures of other logic analyzers
status: testing
summary: Captures of sigrok and PulseView and the exports of Saleae Logic 2 open on the timeline, as a bank of signals and curves.
code:
  - crates/domain/sw_captures/src
  - crates/domain/sw_session/src/recorded_items.rs
  - crates/domain/sw_readers/src/importers.rs
  - crates/commands/sw_sound_commands/src/items_file.rs
  - crates/ui/sw_import_ui/src/window/file/captures.rs
tests:
  - crates/domain/sw_captures/tests/it
  - crates/ui/sw_import_ui/tests/it/captures.rs
  - crates/tests/sw_commands_tests/tests/it/capture_files.rs
  - crates/tests/sw_commands_tests/tests/it/data_importers.rs
  - crates/tests/sw_commands_tests/tests/it/imported_banks.rs
  - crates/product/scopewright/tests/it/import_menu.rs
  - fuzz/fuzz_targets/captures.rs
related: [FILE-1, FILE-3, FILE-26, FILE-38, DATA-6, DATA-15, LA-1, LA-4]
agents:
  area: files
  can: Open a capture of sigrok or PulseView (.sr), or what Saleae Logic 2 exports as Binary or CSV.
  reach: [session.tapes.open_file, data.import]
  lacks: A .sal file is not read; export the raw data from Logic 2 as Binary or CSV.
  words: [sigrok, PulseView, Saleae, Logic 2, logic analyzer, sal]
---

A `.sr` file opens by File, Import, sigrok…, by a drop and by `session.tapes.open_file`. The exports of Logic 2 end in `.bin`
and `.csv` as other files do, so they go through the import window, or `data.import` with the importer named.

- Done: the digital channels are one bank of signals in the order of their numbers, as a capture of a logic analyzer makes, with
  their names and rate. So protocol decoders, measurements and exports work on them. Of channels with one name, the further ones
  get a number behind it.
- Done: a change lies at the time the file says, to the nanosecond. A level the file does not say is not known: an X of a CSV,
  a damaged chunk, a pause between parts of a capture.
- Done: the import window shows the channels, the length and the samples a second before a file is taken in. An export of Logic 2
  that says no rate shows the one that has a sample at every change; a `.sr` file without a rate shows 1 million, with a warning.
- Done: each analog channel is a curve in volts.
- Done: version 2 of the sigrok session file, with its samples in one part or in chunks, packed or not.
- Done: both versions of the binary export of Logic 2, a file for each channel, and the CSV export, digital or analog.
- Done: a `.sal` file is refused with the export that works. Saleae does not document what is inside.
- Done: pauses between parts of a capture are kept. A damaged chunk is a gap, and the samples behind it keep their time.
- Done: what is not read or doubtful is told with the reason: a missing rate, a wrong checksum, damaged lines.
- Done: where lanes of the same file from an earlier version are in the project, they stay, and the import says so.
- Limits: 256 digital and 256 analog channels, 1 TiB of unpacked samples, 65,536 parts of a binary file.
- Left: the channels of several binary files as one lane. Each file is an import of its own, and a decoder takes its wires
  from any lanes.
- Left: tables of decoders. A session file of sigrok has none, and Logic 2 does not document its table. Its CSV opens as a
  table by "Data file…".
