---
id: TL-7
title: Reads of saved and opened projects
status: done
summary: The reads of `capture` answer for every track of the open project, recorded now, saved or opened again, analyses' results too.
code:
  - crates/domain/sw_capture/src/lanes.rs
  - crates/domain/sw_track_reads/src/held.rs
  - crates/domain/sw_track_reads/src/lib.rs
  - crates/domain/sw_reader/src/source.rs
  - crates/domain/sw_reader/src/series.rs
  - crates/domain/sw_reader/src/steps.rs
  - crates/domain/sw_reader/src/numbers.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/closed.rs
  - crates/tests/sw_commands_tests/tests/it/lane_list.rs
  - crates/domain/sw_reader/src/read.rs
agents:
  area: read
  can: Read the tracks, items and statistics of a recording, live or saved, also without its device.
  reach: [capture.tracks, capture.items, capture.summary, capture.measure]
  words: [project, wwt, offline]
---

- `capture.tracks` lists the tracks of each tape's runs, then those of the runs on no tape, such as an analysis's
  result or a decoder's lane, also while it decodes. Each says its tape, whether its run is still written and whether the timeline shows it.
- Every lane of data on the timeline is listed, results kept in memory alone (TL-230) too. The lanes of a compared
  project are not: the reads do not reach it.
- A track has the name on its lane's head, `Sound`, or `Sound (file=ice.wav)` beside another sound. `Captures::lanes`
  makes it for the list, `capture.find`, pictures, links, menus and exports. The file is a field of its own.
- A result says what it was computed from, as its run's record names it, and a spectrogram is of the kind Grid.
- A track is told by the definition its run carries, and a device's items decode by the API saved with the run, so a
  project opened without its device answers as it did while it recorded.
- Times are on the session's clock, also for a recording with a clock of its own, such as a sound file that was moved.
- A sample of a series reads as an item: its channels in the track's unit. A time step of a spectrogram sums up its
  cells: how many, the least, the most and where, the mean.
- A page of the list reads the definitions of the runs it needs, never the items.
