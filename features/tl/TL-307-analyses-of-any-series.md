---
id: TL-307
title: Analyses of any series
status: done
summary: "Spectrum, spectrogram, bursts and XY take a series of any number type, and the views follow the selection to every run."
related: [TL-10, TL-262, TL-283, TL-291]
code:
  - crates/domain/sw_jobs/src/series.rs
  - crates/domain/sw_jobs/src/xy.rs
  - crates/domain/sw_sound/src/spectrum.rs
  - crates/ui/sw_timeline_ui/src/spectrum/mod.rs
  - crates/ui/sw_timeline_ui/src/xy.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/any_series.rs
agents:
  inside: which tracks the analyses take; each analysis tells it
---

The analyses read a series' values through one place, eventfull's `SeriesInput` (AX-36 there), and never ask if a track is
a sound: integers of any width and sign, floats, real or complex, recorded, imported or made by an operator.

- Done: Analyse offers the spectrogram, the bursts, the spectrum and XY on every series lane, a channel split off a
  sound included (`sw_jobs/src/series.rs`).
- Done: the Spectrum view computes what the selection covers: any run of a lane, so a restarted recording too, and any
  track (`series::shown_over`).
- Done: XY pairs channels of two tracks and two runs on one clock, and follows the selection to the runs it covers
  (`xy::pair_over`). Breaking: a saved pair names a run per side; an earlier one opens as a notice with Remove.
- Tests: `sw_timeline_ui/tests/it/any_series.rs`.
