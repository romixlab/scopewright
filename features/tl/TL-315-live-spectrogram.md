---
id: TL-315
title: A live recording's spectrogram keeps up
status: done
summary: A spectrogram begun during a recording shows its lane at once and follows the newest sample, for any series.
related: [TL-10, TL-249, TL-300, TL-307]
code:
  - crates/domain/sw_sound/src/spectrogram.rs
  - crates/domain/sw_jobs/src/spectrogram.rs
  - crates/domain/sw_jobs/src/why.rs
  - crates/ui/sw_timeline_ui/src/analyse.rs
  - crates/ui/sw_timeline_ui/src/drawn.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/sound_card.rs
  - crates/ui/sw_timeline_ui/tests/it/warning.rs
  - crates/tests/sw_sound_import_testkit/tests/it/spectrogram.rs
  - crates/tests/sw_commands_tests/tests/it/spectrogram.rs
agents:
  inside: how a live spectrogram keeps up; TL-300 tells of analyses while recording
---

- Done: the job reads the samples the recording has not sealed yet, and its time steps show without a seal (eventfull's
  AX-17, CORE-206). New settings compute up to the newest sample and follow on.
- Done: the lane shows right after the click, empty and marked as computing, before the first frame is whole.
- Done: a spectrogram that does not start, or fails later, marks its lane as failed with the reason: the sound's lane
  where it has none of its own yet.
- Done: a result whose job was cancelled is told apart from a failed one (`sw_jobs/src/why.rs`), and is no trouble.
- Done: it does so for any series of numbers (TL-307), a converter as well as a sound.
