---
id: TL-13
title: Spectrograms across a reopen
status: done
summary: A saved project lists its spectrograms again, so their lanes keep their settings and Remove.
code:
  - crates/domain/sw_jobs/src/spectrogram.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/spectrogram.rs
agents:
  inside: results stay in a saved project, as anyone expects
---

- Done: the spectrogram is one of the analyses, as bursts and rate are; its run's record names the sound and the
  settings, and an opened project's runs are read for them. `session.analyses.list` lists each with its time steps,
  its track known from the start and no job when found again; contract version 29 (`sw_jobs/src/spectrogram.rs`,
  `analysis.rs`). Test: `sw_commands_tests/tests/it/spectrogram.rs`.
