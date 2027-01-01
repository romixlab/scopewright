---
id: TL-15
title: Bursts lane
status: done
summary: A bursts lane under any series track marks each burst as a span with its peak, rise, energy and centroid.
code:
  - crates/domain/sw_jobs/src/bursts.rs
  - crates/foundation/sw_settings/src/bursts.rs
  - crates/ui/sw_timeline_ui/src/bursts.rs
  - crates/domain/sw_jobs/src/describe.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/bursts.rs
  - crates/ui/sw_timeline_ui/tests/it/bursts.rs
related: [TL-388]
agents:
  area: analyse
  can: Mark each burst of a series as a span with its peak, rise, energy and centroid.
  reach: [session.analyses.start#Bursts, session.analyses.presets]
  words: [click, transient, onset]
---

Bursts lane of any series track (a sound, an ADC channel, a current, a vibration, an RF magnitude), from eventfull's
burst detector (its AX-21), as an events lane under it: one span per burst with its peak, rise, energy and centroid.

- Done: `session.analyses.start` finds them as a job, its run shown as it grows; the on and off levels and ratios in
  dB, the short and long windows, the gap, the longest burst, the centroid's FFT and the channel are its settings,
  and new ones are a new run in place of the old. `session.analyses.list` lists them, also those of a saved project
  opened again, and `drop_bursts` drops them (`sw_jobs/src/producer/bursts.rs`, `sw_jobs/src/bursts.rs`).
- Done: the setting `bursts.presets` names presets of the settings, "Ice crackle" and "Clicks" by default, times
  and levels written with their unit ("250 us", "12 dB"); `session.analyses.presets` lists them, and a preset refused
  is a warning (`sw_settings/src/bursts.rs`, `Commands::use_bursts_presets`). Tests: `sw_commands_tests/tests/it/bursts.rs`.
- Done: a value of a preset that cannot be read is a warning with its key, and the value of "Clicks" stands in for it; the
  preset's other values and the other presets stay. `scopewright check` and `config show` refuse it
  (`sw_settings/src/bursts_read.rs`).
- Done: a series lane's menu offers Analyse ▸ Bursts; the bursts lane's menu ticks the ratio's on and off, the
  short and long windows, the gap and the channel, applies a preset and removes it. An entry the session would
  refuse stays, off, saying why. A burst reads as its peak in dBFS and its centroid, its tooltip every feature
  (`sw_timeline_ui/src/bursts.rs`, `sw_jobs/src/describe.rs`). Tests: `sw_timeline_ui/tests/it/bursts.rs`.
