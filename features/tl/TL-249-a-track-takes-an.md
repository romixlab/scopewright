---
id: TL-249
title: A track takes an analysis several times
status: done
summary: Running a spectrogram, bursts or rate again on a track adds a result lane with its own settings, so results compare side by side.
code:
  - crates/contracts/sw_session_api/src/analyses.rs
  - crates/domain/sw_jobs/src/analysis/lane.rs
  - crates/domain/sw_jobs/src/heads.rs
  - crates/ui/sw_timeline_ui/src/lib.rs
tests:
  - crates/domain/sw_commands/tests/it/spectrogram.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
---

A spectrogram, bursts or rate run again on a track that has one is a result lane of its own beside it, with its own
settings, so two spectrograms of one sound compare side by side. Each lane's head names what sets it apart from its
siblings ("FFT 1024 · Blackman-Harris"), or its number where nothing does.

- Done: `ResultLane` numbers a track's lanes of a kind; `session.analyses.start` takes one (none: a new lane) and
  `drop` the one to drop; each info names its lane (`sw_session_api/src/analyses.rs`). The
  lane is eventfull's result instance (its AX-28), so each has a track of its own and its recipe brings it back on
  open (`sw_jobs/src/analysis/lane.rs`, `start`). Analyse ▸ stays on for a track that has one; the head text is
  `sw_jobs/src/heads.rs`, drawn through eventfull's head extras (`sw_timeline_ui/src/lib.rs`).
- Tests: `sw_commands/tests/it/spectrogram.rs`, `sw_timeline_ui/tests/it/spectrogram.rs`, `sw_jobs/src/heads.rs`.
