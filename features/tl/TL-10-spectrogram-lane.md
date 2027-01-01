---
id: TL-10
title: Spectrogram lane
status: done
summary: Spectrogram lane of any series of numbers, from eventfull's spectrogram producer, as a heat-map lane under it.
code:
  - crates/domain/sw_sound/src/spectrogram.rs
  - crates/domain/sw_jobs/src/spectrogram.rs
  - crates/ui/sw_timeline_ui/src/analyse.rs
tests:
  - crates/tests/sw_sound_import_testkit/tests/it/spectrogram.rs
  - crates/tests/sw_commands_tests/tests/it/spectrogram.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
agents:
  area: analyse
  can: Compute a spectrogram of any series of numbers, as a lane under it.
  reach: [session.analyses.start#Spectrogram]
  words: [FFT, STFT, waterfall]
---

- Done: `session.analyses.start` computes it as a job in batches, its run shown as it grows; FFT size, window, overlap
  and engine (rustfft by default, exact selectable) are its settings, and new ones are a new run in place of the
  old. `session.analyses.list`, `session.analyses.drop` and the `session.jobs` level for real
  (`sw_sound/src/spectrogram.rs`, `sw_jobs/src/spectrogram.rs`, `jobs.rs`). Tests:
  `sw_sound_import_testkit/tests/it/spectrogram.rs`, `sw_commands_tests/tests/it/spectrogram.rs`.
- Done: a series lane's menu offers Analyse ▸ Spectrogram (TL-307); the heat-map lane shows right under it, its menu
  holds the settings, ticked, and Remove; a change computes it again. Each entry is a session command through the
  gate (`sw_timeline_ui/src/analyse.rs`). Test: `sw_timeline_ui/tests/it/spectrogram.rs`.
- Done: a batch is split over the compute pool, on the threads no other job waits for (PLAT-88).
