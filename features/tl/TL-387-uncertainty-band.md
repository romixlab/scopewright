---
id: TL-387
title: A value with its uncertainty
status: wip
summary: A value tells how far off it may be and who says so, in the Inspector, commands and exports; a band on its lane is planned.
related: [TL-382, SCR-4, DATA-5]
code:
  - crates/domain/sw_reader/src/uncertain.rs
  - crates/domain/sw_track_reads/src/sure.rs
  - crates/domain/sw_jobs/src/bands.rs
  - crates/domain/sw_jobs/src/scripted/spread.rs
  - crates/domain/sw_jobs/src/scripted/moments.rs
  - crates/domain/sw_export/src/series/spread.rs
  - crates/domain/sw_export/src/items/uncertain.rs
  - crates/contracts/sw_session_api/src/bands.rs
  - crates/domain/sw_commands/src/session/bands.rs
  - crates/ui/sw_inspector_ui/src/words.rs
  - crates/ui/sw_timeline_ui/src/lane_bands.rs
tests:
  - crates/domain/sw_reader/src/uncertain.rs
  - crates/domain/sw_track_reads/src/sure.rs
  - crates/domain/sw_jobs/src/scripted
  - crates/tests/sw_commands_tests/tests/it/scripted.rs
  - crates/ui/sw_timeline_ui/src/lane_bands.rs
agents:
  area: read
  can: Read how far off a value may be and who says so, and turn the band of its track off.
  reach: [capture.values_at, capture.value_at, session.bands.get, session.bands.show]
  lacks: The timeline draws no band yet, and no device declares an accuracy.
  words: [uncertainty, accuracy, tolerance, error bar, standard deviation, plus minus]
---

- There are two sources: the accuracy that a device declares for an item in its API, a part of the reading and a fixed part, and the
  spread of an average that the app computed. A track without a source has no uncertainty: none is ever assumed.
- The value reads as `1.204 ± 0.003 V` at the playhead, in the list and the details of the Inspector, and in its copied table. The
  tooltip names the source and the numbers. `capture.values_at` has it as `uncertainty`, with its source.
- `average(input, from, to)` of an analysis script adds the mean of the samples with their standard deviation. A value that a
  script adds itself has none.
- The deviations are a series of their own in the run of the means, tied to it by a relation of the tape. No list and no lane shows
  it, and a project opened again finds it.
- An export of such a track has the column "Uncertainty", empty or NaN where nothing is known. Formats of blocks of samples leave it
  out and say so.
- `session.bands.get` tells the source of a track's band, or why there is none. `session.bands.show` turns the band off or on; the
  project keeps that, and one undo takes it back. The entry "Uncertainty band" of a lane's menu does the same.

Missing:

- The band itself. `eventfull_timeline` draws no area under a curve: a call is missing that gives a lane its lower and upper edge,
  from a track of deviations or from an accuracy. Until then the entry in the lane's menu is disabled and says why.
- The accuracy of a device. `ww_self::Meta` and `ww_self::Field` have no field for it, so no API declares one. `declared` in
  `sw_reader` is the one place to read it.
- A span saved to another tape keeps no relations, so the copy of a mean has no uncertainty.
- The tables of items of one run in an export have no column for a declared accuracy.
- The Python package lists the deviations as a track of their own, `± <name>`.
