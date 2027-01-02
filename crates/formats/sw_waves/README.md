# sw_waves

The waveforms of simulations and logic analyzers on the timeline (FILE-38, FILE-40). It reads VCD, the text
format of IEEE 1364, FST of GTKWave, Verilator and others, and GHW of GHDL.

- `vcd` and `ghw` read their formats in pieces: the definitions first, then the changes. They hold neither the file nor
  its changes.
- `fst` reads block by block at the places it asks for, and unpacks only the signals taken in.
- `Levels` is the value of a signal with nine levels a bit, `keep` where the changes go: a bank for the signals with
  levels, a track of items for each real number, text and event.
- `add` puts the reader into a module of file readers. Its setting `scopes` says which scopes are taken in.
- `LevelsDescriber` and `TextDescriber` tell the items as text.

Layer `formats`. A file is untrusted: each count and length has a limit, a cut or damaged file is read as far as it goes,
and what is not read is told with the reason. The fuzz targets `vcd`, `fst` and `ghw` run over the readers
and their corpora replay in the tests.

## Why it is so

- The formats are read here and not by the `wellen` crate. That crate reads VCD, FST and GHW without C, but panics on
  damaged FST and GHW files, sizes memory by numbers in them, holds a GHW file whole, and reads by itself where the
  reader contract hands it the bytes.
- FST is read by place and not in pieces: the table of the signals stands at the end of each block, and the names often at
  the end of the file.
- FastLZ is unpacked here, in a few lines. zlib and LZ4 come from `flate2` and `lz4_flex`, which are pure Rust.
- The layout of FST is the one its author describes, that of GHW comes from files and from descriptions by others. Nothing is
  taken from the sources of GHDL, which has the GPL.
- The signals of a file are one bank. A track each would end at some 1,000 signals, and a design has many times that. The
  definitions of the banks may have 2.5 MiB, as what a reader finds is one message of at most 4 MiB. Past the wires that one
  bank may have, the next one follows, at most four.
- A bank counts nanoseconds as the session does, and no time is rounded. So where the step of a file is no whole number of
  nanoseconds, each signal stays a track of items, and what a time has below a nanosecond stands in its item.
- Every GHW file counts femtoseconds. So it is read twice: first up to a change between two nanoseconds, and only with such a
  one is each signal a track.
