---
id: FILE-16
title: Export a series
status: done
summary: A numeric track is written to a file, exactly, as CSV, Excel or tab-separated text, and as sound or NPY.
code:
  - crates/domain/sw_export/src/series.rs
  - crates/domain/sw_export/src/series/channels.rs
tests:
  - crates/domain/sw_export/tests/it/series.rs
related: [FILE-15, FILE-8, FILE-25]
agents:
  inside: the export of samples, told by FILE-15
---

A column of time and one per channel, with every sample as it was recorded.

- Done: integers and scaled values stay exact; a scale that does not fit is written as 64-bit floats and named as a
  loss. A stretch not recorded is missing, never zero (`sw_export/src/series.rs`).
- Done: runs of different rates in one span are refused with the reason.
- Done: a sound starts as WAV, any other series as CSV; the preview of a sound file shows its waveform (FILE-15).
- Done: WAV, FLAC and NPY from the same source (CORE-227 and CORE-229 of eventfull).
