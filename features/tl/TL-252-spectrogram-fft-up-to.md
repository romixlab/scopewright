---
id: TL-252
title: Spectrogram FFT up to 8M points
status: wip
summary: A spectrogram's FFT takes up to 2^23 points, and each size in the menu tells its frame's length in time.
code:
  - crates/contracts/sw_session_api/src/spectrogram.rs
  - crates/contracts/sw_api_types/src/spectrum.rs
  - crates/domain/sw_jobs/src/spectrogram.rs
  - crates/domain/sw_sound/src/spectrogram.rs
tests:
  - crates/tests/sw_sound_import_testkit/tests/it/spectrogram.rs
---

A spectrogram's FFT takes up to 8 388 608 points (2^23), the menu's sizes from 256 up, each enabled; each size's hover
gives its frame's length in time at the sound's rate ("Frames of 4096 samples, 85.3 ms at 48 kHz"). A sound shorter than
one frame keeps its heat-map lane, which says why it is empty ("shorter than one frame: 1000 of 4096 samples").

- Done: `FFT_MAX` (`sw_api_types/src/spectrum.rs`); `FFT_SIZES`, `frame_words` and `rate_of`
  (`sw_jobs/src/spectrogram.rs`); `Spectrogram::finish` shows the empty track of a sound read whole
  (`sw_sound/src/spectrogram.rs`). Tests: `sw_jobs/src/spectrogram.rs`, `sw_sound_import_testkit/tests/it/spectrogram.rs`
  (`a_clip_shorter_than_one_frame_shows_an_empty_track_with_a_note`).
- Missing: the eventfull pin. The 2^23 batch bound (eventfull AX-29) and the lane's note (eventfull AX-30) come
  with it; until then the producer refuses an FFT over 65 536 points and the build lacks `Producer::end`.
