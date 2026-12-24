---
id: FILE-16
title: Export a series
status: planned
summary: A numeric track is written to a file, exactly, as CSV, Excel or tab-separated text, and as sound or NPY.
code:
  - crates/domain/sw_export/src/series.rs
tests:
  - crates/domain/sw_export/tests/it/series.rs
related: [FILE-15, FILE-8]
---

A column of time and one per channel, with every sample as it was recorded.

- Left: the source of samples; integers and scaled values stay exact, a stretch not recorded is missing, never zero.
- Left: runs of different rates in one span are refused with the reason.
- Left: WAV, FLAC and NPY from the same source (CORE-227 and CORE-229 of eventfull).
