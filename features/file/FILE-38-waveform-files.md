---
id: FILE-38
title: Waveform files read
status: testing
summary: A VCD file of a simulation or a logic analyzer opens on the timeline, a lane for each signal under its scopes.
code:
  - crates/formats/sw_waves/src
  - crates/domain/sw_session/src/recorded_items.rs
  - crates/contracts/sw_items/src/wave.rs
  - crates/domain/sw_readers/src/importers.rs
  - crates/commands/sw_sound_commands/src/items_file.rs
  - crates/ui/sw_import_ui/src/window/file/waves.rs
tests:
  - crates/formats/sw_waves/tests/it
  - crates/ui/sw_import_ui/tests/it/waves.rs
  - crates/tests/sw_commands_tests/tests/it/vcd_files.rs
  - crates/tests/sw_commands_tests/tests/it/imported_banks.rs
  - crates/tests/sw_commands_tests/tests/it/data_importers.rs
  - crates/product/scopewright/tests/it/import_menu.rs
  - fuzz/fuzz_targets/vcd.rs
related: [FILE-3, FILE-26, FILE-28, FILE-40, DATA-15, LA-1, GPIO-3]
agents:
  area: files
  can: Open a VCD file of a simulation or logic analyzer, a lane for each signal, and pick its scopes.
  reach: [session.tapes.open_file, data.import]
  words: [waveform, simulation, Verilog, VHDL, GTKWave]
---

File, Import, VCD… and a drop open the import window, which lists the scopes of the file. `session.tapes.open_file` takes
in all of it, and `data.import` the scopes named in the setting `scopes` of the group `tech.vhrd.scopewright-readers.waves`.

- Done: lanes that an earlier version read from the same file stay beside the bank, and the import says so.
- Done: the signals with levels are one bank of the file, in the order of the file, with their scopes, widths and kinds. Each bit has one of nine
  levels: 0, 1, X, Z, U, W, L, H and `-`. The timeline draws each signal as a lane under its scopes.
- Done: a second name of a signal in the bank is a name of it too.
- Done: a file whose step is no whole number of nanoseconds keeps each signal as a track of items, as a bank counts whole
  nanoseconds. Files read by earlier versions stay as they are.
- Done: a real number is a curve, a string a state, an event an instant, each on a track of its own. A glitch
  without a length is kept.
- Done: times are exact. The timeline counts nanoseconds, and what a time has below one stands in its item, in femtoseconds.
  No time is rounded to fit a bank.
- Done: a file whose times need steps too fine for its length is refused with the limit, 2 h 34 min for steps of 1 fs. One that
  counts in femtoseconds but has whole picoseconds may be a thousand times as long.
- Done: the window lists the scopes with their counts of signals, finds one by name, and looks at the file anew after a pick.
- Done: a cut file gives its good part and says so. One that is cut exactly after a line cannot be told from a whole one.
- Done: the memory does not grow with the changes of a file.
- Done: what is not read is listed with the reason: ports with strengths, infinite numbers, times past the end of the
  timeline. A second name of a track of items makes no track of its own and is told.
- Limits: the definitions of the banks have 2.5 MiB, some 50,000 signals with names of 16 letters, as all that a reader finds
  is one message of at most 4 MiB. 65,535 bits a signal. 1,000 tracks of items, 4,096 bits each.
- Limits: 16 Mi bits in one bank. Past them the next one follows, `adder.vcd (2)`, at most four.
- Limits: 1,024 scopes in the list, scopes 64 deep. A longer list has the outer scopes alone.
- Left: a file of picoseconds as a bank, once the clock of a run can be finer than a nanosecond.
- Done: where the clock of a run sits on the session's is an exact place (`sw_session_clock::ClockPlace`), which takes ticks of any
  length. What counts nanoseconds alone refuses a run of other ticks and says so.
- Left, by the piece that a `TODO(FILE-38)` names. S2: runs with ticks of their own, placed, moved, copied and saved. S3: session
  times finer than a nanosecond. S4: the timeline at such times. S5: VCD, FST and GHW files as banks at any step. S6: decoders.
  S7: exports, analyses, sound, derived tables and the Python package. S8: links and scripts.
