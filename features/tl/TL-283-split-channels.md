---
id: TL-283
title: Split channels
status: done
summary: Operators ▸ Split channels makes a track of each channel of any series of several; they follow a recording and are saved.
code:
  - crates/domain/sw_jobs/src/operator.rs
  - crates/domain/sw_producers/src/operator.rs
  - crates/domain/sw_commands/src/session/analyses.rs
  - crates/ui/sw_timeline_ui/src/operators.rs
tests:
  - crates/domain/sw_jobs/src/operator.rs
  - crates/tests/sw_commands_tests/tests/it/split.rs
  - crates/tests/sw_commands_tests/tests/it/sound_card.rs
  - crates/ui/sw_timeline_ui/tests/it/split.rs
agents:
  area: analyse
  can: Split a series of several channels into a track per channel.
  reach: [session.analyses.split]
  words: [channel, stereo, operator]
---

- Done: the lane menu's Operators ▸ Split channels, on every series lane; with one channel it is off and says why. The
  command `session.analyses.split` does the same for an agent.
- Done: one job reads a run for all its channels, through eventfull's `eventfull_series_op` (AX-35). The tracks grow
  with a recording, and a later run on the same track is split as well.
- Done: the tracks stand under their source, "adc · channel 1", each head naming its channel. They are saved with the
  project; a split saved half done is made whole when the project opens.
- Done: a split made before is found again. Only the channels removed since are made anew.
- Later: operators that compute, such as a sum or a product of tracks, in the same menu.
