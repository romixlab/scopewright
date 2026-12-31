# sw_waves

The waveforms of simulations and logic analyzers on the timeline (FILE-38). So far VCD files, the text format of
IEEE 1364 that simulators, sigrok and GTKWave write.

- `vcd` reads the format in pieces: the definitions first, then the changes. It holds neither the file nor its changes.
- `Levels` is the value of a signal with nine levels a bit, `keep` where the changes go: items on a track for each signal.
- `add` puts the reader into a module of file readers. Its setting `scopes` says which scopes are taken in.
- `LevelsDescriber` and `TextDescriber` tell the items as text.

Layer `domain`. A file is untrusted: each count and length has a limit, a cut or damaged file is read as far as it goes,
and what is not read is told with the reason. The fuzz target `vcd` runs over the reader and its corpus replays in the
tests.

## Why it is so

- The format is read here and not by the `wellen` crate. That crate reads VCD, FST and GHW without C, but panics on
  damaged FST and GHW files, sizes memory by numbers in them, holds a GHW file whole, and reads by itself where the
  reader contract hands it the bytes.
- A signal is a track of items. The store has no track of level changes with four or nine levels. `keep` is the one
  file to change once it has.
- A track counts nanoseconds as the session does. What a time has below a nanosecond stands in its item, so no time is
  rounded.
