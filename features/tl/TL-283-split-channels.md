---
id: TL-283
title: Operators on series
status: done
summary: "Operators in a series lane's menu split its channels, or compute a track of it or of two: sum, product, ratio, integral."
code:
  - crates/domain/sw_jobs/src/operator.rs
  - crates/domain/sw_jobs/src/operator
  - crates/domain/sw_producers/src/operator.rs
  - crates/domain/sw_producers/src/computed
  - crates/commands/sw_commands/src/session/analyses.rs
  - crates/ui/sw_timeline_ui/src/operators.rs
  - crates/ui/sw_timeline_ui/src/scale.rs
tests:
  - crates/domain/sw_jobs/src/operator.rs
  - crates/domain/sw_jobs/src/operator
  - crates/domain/sw_producers/tests/it/computed.rs
  - crates/tests/sw_commands_tests/tests/it/split.rs
  - crates/tests/sw_commands_tests/tests/it/computed.rs
  - crates/tests/sw_commands_tests/tests/it/sound_card.rs
  - crates/ui/sw_timeline_ui/tests/it/split.rs
  - crates/ui/sw_timeline_ui/tests/it/operators.rs
agents:
  area: analyse
  can: "Split a series into a track per channel, or make one of it or of two: sum, product, ratio, integral."
  reach: [session.analyses.split, session.analyses.sum, session.analyses.difference, session.analyses.product, session.analyses.ratio, session.analyses.scale, session.analyses.absolute, session.analyses.derivative, session.analyses.integral]
  words: [channel, stereo, operator, multiply, power, resistance, charge, slope]
---

- Done: the lane menu's Operators ▸ Split channels, on every series lane; with one channel it is off and says why. The
  command `session.analyses.split` does the same for an agent.
- Done: one job reads a run for all its channels, through eventfull's `eventfull_series_op` (AX-35). The tracks grow
  with a recording, and a later run on the same track is split as well.
- Done: the tracks stand under their source, "adc · channel 1", each head naming its channel. They are saved with the
  project; a split saved half done is made whole when the project opens.
- Done: a split made before is found again. Only the channels removed since are made anew.
- Done: of two tracks their sum, difference, product or ratio. The menu lists the other series by name, those of the same
  clock first; one that does not go with the lane is off and says why.
- Done: the entries that name another series, XY with among them, are made for the lane whose menu is open alone
  (`open_menu.rs`): each list looks at every series of the project.
- Done: the second track is read at the times of the first, straight between its samples. Where it has a gap or does not
  reach, and where a ratio divides by 0, the result has a gap.
- Done: of one track its values scaled and moved, their absolute value, the change per second and the integral. An
  integral is 0 at the first sample and anew after each gap; its lane's head says so.
- Done: the unit follows. V times A is W, V by A is Ω, A integrated is C; where no name exists it is made of both, `V²`.
  Two quantities are not added. Values in mV are brought to V first.
- Done: several channels are computed one by one; a track of one channel goes with each.
- Done: each has its command, `session.analyses.sum` to `integral`. A result follows a recording, is saved with its
  project and is computed again when either track changed.
- Later: a second track on another clock, once two clocks are placed on each other exactly enough to read one by the other.
