# sw_waves

The waveforms of simulations and logic analyzers on the timeline (FILE-38). So far VCD files, the text format of
IEEE 1364 that simulators, sigrok and GTKWave write.

- `vcd` reads the format in pieces: the definitions first, then the changes. It holds neither the file nor its changes.
- `Levels` is the value of a signal with nine levels a bit, `keep` where the changes go: one bank for the signals with
  levels, a track of items for each real number, text and event.
- `add` puts the reader into a module of file readers. Its setting `scopes` says which scopes are taken in.
- `LevelsDescriber` and `TextDescriber` tell the items as text.

Layer `domain`. A file is untrusted: each count and length has a limit, a cut or damaged file is read as far as it goes,
and what is not read is told with the reason. The fuzz target `vcd` runs over the reader and its corpus replays in the
tests.

## Why it is so

- The format is read here and not by the `wellen` crate. That crate reads VCD, FST and GHW without C, but panics on
  damaged FST and GHW files, sizes memory by numbers in them, holds a GHW file whole, and reads by itself where the
  reader contract hands it the bytes.
- The signals of a file are one bank. A track each would end at some 1,000 signals, and a design has many times that. The
  definition of a bank may have 2.5 MiB, as what a reader finds is one message of at most 4 MiB.
- A bank counts nanoseconds as the session does, and no time is rounded. So where the step of a file is no whole number of
  nanoseconds, each signal stays a track of items, and what a time has below a nanosecond stands in its item.
