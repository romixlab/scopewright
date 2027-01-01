# sw_waves

The waveforms of simulations and logic analyzers on the timeline (FILE-38, FILE-40). It reads VCD, the text
format of IEEE 1364, FST of GTKWave, Verilator and others, and GHW of GHDL.

- `vcd` and `ghw` read their formats in pieces: the definitions first, then the changes. They hold neither the file nor
  its changes.
- `fst` reads block by block at the places it asks for, and unpacks only the signals taken in.
- `Levels` is the value of a signal with nine levels a bit, `keep` where the changes go: items on a track for each signal.
- `add` puts the reader into a module of file readers. Its setting `scopes` says which scopes are taken in.
- `LevelsDescriber` and `TextDescriber` tell the items as text.

Layer `domain`. A file is untrusted: each count and length has a limit, a cut or damaged file is read as far as it goes,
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
- A signal is a track of items. The store has no track of level changes with four or nine levels. `keep` is the one
  file to change once it has.
- A track counts nanoseconds as the session does. What a time has below a nanosecond stands in its item, so no time is
  rounded.
