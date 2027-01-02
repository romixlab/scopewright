---
id: FILE-40
title: FST and GHW files read
status: testing
summary: An FST file of GTKWave or Verilator and a GHW file of GHDL open as a VCD file does, a lane for each signal.
code:
  - crates/formats/sw_waves/src/fst
  - crates/formats/sw_waves/src/ghw
  - crates/formats/sw_waves/src/import
  - crates/domain/sw_readers/src/importers.rs
  - crates/commands/sw_sound_commands/src/items_file.rs
tests:
  - crates/formats/sw_waves/tests/it
  - crates/domain/sw_readers/tests/it/contract.rs
  - crates/tests/sw_commands_tests/tests/it/simulation_files.rs
  - crates/tests/sw_commands_tests/tests/it/data_importers.rs
  - crates/product/scopewright/tests/it/import_menu.rs
  - fuzz/fuzz_targets/fst.rs
  - fuzz/fuzz_targets/ghw.rs
related: [FILE-3, FILE-26, FILE-38, DATA-15]
agents:
  area: files
  can: Open an FST or GHW file of a simulation, a lane for each signal, and pick its scopes.
  reach: [session.tapes.open_file, data.import]
  lacks: A GHW file packed by gzip is unpacked by hand first.
  words: [waveform, simulation, GTKWave, Verilator, GHDL, VHDL]
---

File, Import, FST… and GHW…, a drop, `session.tapes.open_file` and `data.import` take these files as they take a VCD file
(FILE-38): the same scopes, setting, bank, tracks, levels, exact times and limits.

- Done: the signals with levels are one bank of the file, with the kinds of their scopes and signals, where the step of an
  FST file is a whole number of nanoseconds, and where a GHW file changes at whole nanoseconds alone. Every GHW file counts
  femtoseconds, so its changes are read once before, up to the first between two nanoseconds.
- Done: FST with its blocks packed by zlib, LZ4 or FastLZ, its names by gzip or LZ4, and a file packed as a whole. Only
  the changes of the signals taken in are unpacked.
- Done: a damaged FST block of changes is passed over and told. Its signals keep their level up to the next block, which begins with its own
  values.
- Done: GHW of either byte order. A vector of bits is one signal, a record a signal for each field, an array of vectors a
  signal for each, an enumeration a state.
- Done: a file whose times need steps too fine for its length is refused with the limit, as for VCD.
- Done: no number in a file sizes memory by itself: each count and length has a limit, and bytes are taken as they come.
- Limits: 256 MiB for an FST file packed as a whole and for the changes of one block, 128 MiB for its names.
- Left: a GHW file packed by gzip or bzip2. It is refused with the advice to unpack it.
