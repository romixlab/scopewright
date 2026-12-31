---
id: TL-252
title: Spectrogram FFT up to 8M points
status: done
summary: A spectrogram's FFT takes up to 2^23 points, and each size in the menu tells its frame's length in time.
code:
  - crates/contracts/sw_analyses_api/src/spectrogram.rs
  - crates/contracts/sw_api_types/src/spectrum.rs
  - crates/domain/sw_jobs/src/spectrogram.rs
  - crates/domain/sw_sound/src/spectrogram.rs
tests:
  - crates/tests/sw_sound_import_testkit/tests/it/spectrogram.rs
agents:
  inside: a limit of the spectrogram's settings, which TL-10 tells
---

A spectrogram's FFT takes up to 8 388 608 points (2^23), the menu's sizes from 256 up, each enabled; each size's hover
gives its frame's length in time at the sound's rate ("Frames of 4096 samples, 85.3 ms at 48 kHz"). A sound shorter than
one frame keeps its heat-map lane, which says why it is empty ("shorter than one frame: 1000 of 4096 samples").

- Done: `FFT_MAX` (`sw_api_types/src/spectrum.rs`); `FFT_SIZES`, `frame_words` and `rate_of`
  (`sw_jobs/src/spectrogram.rs`); `Spectrogram::finish` shows the empty track of a sound read whole
  (`sw_sound/src/spectrogram.rs`). Tests: `sw_jobs/src/spectrogram.rs`, `sw_sound_import_testkit/tests/it/spectrogram.rs`
  (`a_clip_shorter_than_one_frame_shows_an_empty_track_with_a_note`).
- Done: eventfull's producer takes an FFT of 2^23 points (its AX-29) and notes why a lane is empty (its AX-30).
