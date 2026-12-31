---
id: TL-243
title: A second source's spectrogram landed on the first's lane
status: done
summary: A spectrogram of a second sound track landed on the first's heat-map lane and hid its result.
tests:
  - crates/tests/sw_commands_tests/tests/it/spectrogram.rs
agents:
  inside: a bug fixed in where a result is shown
---

Computing a spectrogram of a second sound track put its result on the first's heat-map lane, a layer that hid the
earlier one: eventfull's result track took one identity for every source. Fixed by eventfull's AX-27 (a result track's
identity takes its input's), already in the eventfull 0.109 that 1b25c5b pinned. Test:
`sw_commands_tests/tests/it/spectrogram.rs`
(`two_sound_tracks_spectrograms_land_on_lanes_of_their_own_and_a_rerun_touches_only_its_own`).
