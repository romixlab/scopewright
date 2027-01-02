---
id: TL-244
title: An analysis follows its lane
status: done
summary: A spectrogram, bursts or rate is of a lane, not of one run.
code:
  - crates/domain/sw_jobs/src/analysis/lane.rs
  - crates/foundation/sw_settings/src/analysis.rs
  - crates/domain/sw_jobs/src/offers.rs
  - crates/commands/sw_sound_commands/src/reading.rs
  - crates/domain/sw_jobs/src/analysis/mod.rs
  - crates/domain/sw_jobs/src/recipes.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/lanes.rs
related: [FILE-4]
agents:
  inside: how a result covers the runs of its lane; TL-10, TL-15 and TL-17 tell of the results
---

It covers every run placed on its track, such as a file dropped onto it (FILE-4), a part per run over that run's own
span, so the gap between two files stays a gap. All parts show on one result lane.

- Done: a start on a lane begins the parts it lacks with the lane's settings, or every part anew with other
  settings; Remove drops every part (`sw_jobs/src/analysis/lane.rs`, `start`). A run placed later gets its part at
  once, or waits where the kind's setting `analysis.<kind>.added` is `wait` (`sw_settings/src/analysis.rs`); the
  result lane then offers Compute (`sw_jobs/src/offers.rs`, `compute_entry`). Removing a file's run drops its
  part (`lane::fill`, called by `sw_sound_commands/src/reading.rs`, `onto.rs` and at a part's end). A part shows over
  its input's span (`sw_jobs/src/analysis/mod.rs`, `range_of`). The recipe names the lane by its input track, so
  an opened project computes the parts it lacks (`sw_jobs/src/recipes.rs`, `resume`). Contract v37.
- The parts lie by where they are placed, then by the order they were begun, never by run id: eventfull orders
  the unsaved runs' layers so (CORE-188).
- Tests: `sw_commands_tests/tests/it/lanes.rs`, swept over process records so the runs' ids come in either order.
