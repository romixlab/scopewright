---
id: TL-300
title: Analyses follow a recording
status: done
summary: An analysis of a track still recorded follows it until the recording ends, after a settings change too.
related: [TL-10, TL-15, TL-17, TL-255, TL-283, TL-315]
code:
  - crates/domain/sw_jobs/src/analysis/growth.rs
  - crates/domain/sw_jobs/src/analysis/run.rs
  - crates/domain/sw_jobs/src/analysis/lane.rs
  - crates/domain/sw_session/src/tapes.rs
  - crates/domain/sw_sound/src/spectrogram.rs
  - crates/domain/sw_producers/src/bursts.rs
  - crates/domain/sw_producers/src/edge.rs
  - crates/domain/sw_producers/src/follow.rs
  - crates/domain/sw_producers/src/operator.rs
tests:
  - crates/domain/sw_producers/tests/it/edge.rs
  - crates/ui/sw_timeline_ui/tests/it/sound_card.rs
  - crates/ui/sw_timeline_ui/tests/it/rate.rs
  - crates/tests/sw_commands_tests/tests/it/bursts.rs
agents:
  area: analyse
  can: Analyse a track while it still records; the result grows with it.
  reach: [session.analyses.start]
  words: [live, follow]
---

A spectrogram, the bursts, a rate, a filter and a heat map grow with the recording they read.

- Done: a job that read all its input holds waits for more of it, its phase "following live", and ends once the
  recording ends and all of it is read. Stop on the job, or a drop of the result, ends it at once.
- Done: a device recording's run stays open in the store after Stop, until a save, so the session says whether a run
  still grows (`Tapes::grows`).
- Done: one job loop follows for every kind, the operators (TL-283) included; it waits on the
  store's changes, no timer.
- Done: a settings change computes the result again from the recording's start and follows it on (`lane.rs`).
- Done: an analysis over a span (TL-255) ends once the recording holds its span, not with the recording.
- Done: the result's lane shows while it is computed; eventfull says an unsaved run is put (its CORE-203).
- Done: a spectrogram (TL-315), a channel split (TL-283) and bursts read the newest samples, before a chunk holds them.
  A burst shows once it ended.
- Done: a result being computed says how far it is complete after each step (`edge.rs`), so its lane shows the share
  of the input done. A rate is complete a window before the last event read, bursts the longest burst before it.
- Done: events that came late count in that edge where the input was closed before the analysis began, and in the events
  a filter lane found again holds. Bursts have none: the samples they are read from only go forward.
- A rate, a filter and a heat map read events, and see those their writer has sealed.
- Tests: `sw_timeline_ui/tests/it/sound_card.rs` (a spectrogram followed over a change of its FFT size to the stop; a
  span's ends while the card records), `rate.rs` (a UART's rate begun live counts what comes after and ends at Stop).
