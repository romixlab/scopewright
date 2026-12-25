---
id: TL-291
title: Spectrum view
status: done
summary: A Spectrum view beside the timeline draws a series' level against frequency, averaged over the selected span.
related: [TL-10, TL-262, TL-307]
code:
  - crates/domain/sw_sound/src/spectrum.rs
  - crates/domain/sw_jobs/src/spectrum.rs
  - crates/ui/sw_timeline_ui/src/spectrum/mod.rs
  - crates/ui/sw_timeline_ui/src/spectrum/plot.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/spectrum.rs
  - crates/domain/sw_sound/tests/it/spectrum.rs
---

A widget beside the timeline that draws the level of any series of numbers in dB at full scale against frequency, with zoom, pan and
a hover readout, on egui_plot.

- Done: Analyse ▸ Spectrum on a series lane and Analyse span ▸ Spectrum on a selection open it for that series; from
  the widget menu it takes the first series the selection covers (`sw_jobs/src/spectrum.rs`).
- Done: it is empty until the first selection, then follows each new one, to every run and track (TL-307). A cleared selection keeps the last
  spectrum, headed "Last selection"; Hold keeps the span shown while others are selected.
- Done: the FFT's size (`FFT_SIZES`, the list of the spectrogram's menu), its window and a log frequency axis are in the
  toolbar. The plot draws at most two points a pixel column. The FFT runs on the session's pool for
  blocking work.
- Done: a span of more than `SPECTRUM_SAMPLES_MAX` samples is read in pieces spread evenly over it, and the heading
  says how much was read (`sw_sound/src/spectrum.rs`).
- Done: Copy and "Export…" in the toolbar; the window starts with the spectrum shown and offers the rest (FILE-15).
- Tests: `sw_timeline_ui/tests/it/spectrum.rs` (the tone's peak, clearing, Hold; the snapshot `spectrum_of_span`),
  `sw_sound/tests/it/spectrum.rs` (a span read in part).
