# sw_dbc

DBC files: the messages and signals of a CAN bus as data, read as far as a file goes, and a frame's bits turned into
numbers with units.

- `parse` reads a file into a `Database`. A statement with a mistake is left out and told as a `Problem` with its line;
  the rest of the file is read. Every list has a `_max` limit.
- A file is read twice: a value table, a comment, a cycle time or the selector of a signal may stand before its message.
- `Message::picked` gives the signals a frame carries: of a multiplexed message, those its selectors pick, also where
  one selector picks another (`SG_MUL_VAL_`).
- `Signal::raw` cuts a signal's bits out of the data, in Intel or Motorola order, as a whole number or a float;
  `Signal::value` scales the number.
- `known_unit` finds the unit a file's text names, `km/h` or `rpm`. A text it does not know stays text.

The crate opens no file. The decoder is `sw_decode_dbc`; the CAN panel and the command API read the same `Database`. The
fuzz target is `dbc` in the `fuzz` folder of the repository; `tests/it/corpus.rs` replays its corpus.

Layer `foundation`. `no_std` with `alloc`, so the decoder also runs in a sandbox.
