---
id: TL-10
title: Spectrogram lane
status: done
summary: Spectrogram lane of a sound or any numeric series, from eventfull's spectrogram producer, as a heat-map lane under it.
code:
  - crates/domain/sw_sound/src/spectrogram.rs
  - crates/domain/sw_jobs/src/spectrogram.rs
  - crates/ui/sw_timeline_ui/src/analyse.rs
tests:
  - crates/domain/sw_sound/tests/it/spectrogram.rs
  - crates/domain/sw_commands/tests/it/spectrogram.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
---

- Done: `session.analyses.start` computes it as a job in batches, its run shown as it grows; FFT size, window, overlap
  and engine (rustfft by default, exact selectable) are its settings, and new ones are a new run in place of the
  old. `session.analyses.list`, `session.analyses.drop` and the `session.jobs` level for real
  (`sw_sound/src/spectrogram.rs`, `sw_jobs/src/spectrogram.rs`, `jobs.rs`). Tests:
  `sw_sound/tests/it/spectrogram.rs`, `sw_commands/tests/it/spectrogram.rs`.
- Done: a sound lane's menu offers Analyse ▸ Spectrogram; the heat-map lane shows right under the sound, its menu
  holds the settings, ticked, and Remove; a change computes it again. Each entry is a session command through the
  gate (`sw_timeline_ui/src/analyse.rs`). Test: `sw_timeline_ui/tests/it/spectrogram.rs`.
