---
id: TL-291
title: Spectrum view
status: done
summary: A Spectrum view beside the timeline draws a series' level against frequency, with tones, harmonics, cursors and limits.
related: [TL-10, TL-262, TL-307]
code:
  - crates/domain/sw_sound/src/spectrum.rs
  - crates/domain/sw_sound/src/tones.rs
  - crates/domain/sw_jobs/src/spectrum.rs
  - crates/ui/sw_timeline_ui/src/spectrum/mod.rs
  - crates/ui/sw_timeline_ui/src/spectrum/compute.rs
  - crates/ui/sw_timeline_ui/src/spectrum/chart.rs
  - crates/ui/sw_timeline_ui/src/spectrum/plot.rs
  - crates/ui/sw_timeline_ui/src/spectrum/readout.rs
  - crates/ui/sw_linked_ui/src/frequency.rs
  - crates/ui/sw_timeline_ui/src/frequency.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/spectrum.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrum_chart.rs
  - crates/tests/sw_sound_import_testkit/tests/it/spectrum.rs
agents:
  area: views
  can: Open a spectrum of a series, with its tones, harmonics and limits.
  reach: [layouts.open_widget#spectrum-view]
  lacks: The numbers of a spectrum come from the question `spectrum` of `capture.ask`.
  words: [FFT, harmonics, THD]
---

A widget beside the timeline that draws the level of any series of numbers in dB against frequency, on the chart core
(`ve_chart_ui`), with its zoom, pan, card, pins and keyboard.

- Done: Analyse ▸ Spectrum on a series lane and Analyse span ▸ Spectrum on a selection open it for that series; from
  the widget menu it takes the first series the selection covers (`sw_jobs/src/spectrum.rs`).
- Done: it is empty until the first selection, then follows each new one, to every run and track (TL-307). A cleared selection keeps the last
  spectrum, headed "Last selection"; Hold keeps the span shown while others are selected.
- Done: the FFT's size (`FFT_SIZES`, the list of the spectrogram's menu), its window and a log frequency axis are in the
  toolbar. The FFT, the tones and the lines are made on the session's pool for blocking work; a frame reads a few points for
  each pixel, whatever the size of the FFT.
- Done: a span of more than `SPECTRUM_SAMPLES_MAX` samples is read in pieces spread evenly over it, and the heading
  says how much was read (`sw_sound/src/spectrum.rs`).
- Done: Copy and "Export…" in the toolbar; the window starts with the spectrum shown and offers the rest (FILE-15).
- Done: Peaks names the tones on the chart and lists them: frequency, power of the whole peak, level to the fundamental.
  Harmonics are named, also where they fold back at half the rate; any tone can be the fundamental, which is followed.
  THD, THD+N, SNR, SFDR and the noise stand under the list, the noise floor is a dashed line (`sw_sound/src/tones.rs`).
- Done: cursors A and B by a click and Shift and a click, a row of the list, the menu or a typed frequency, with the
  difference; limits between two frequencies, which say where and by how much they are passed.
- Done: 0 dB is a mean square of 1, a full-scale sine, the fundamental, a density per hertz, or a calibrated dBV, dBu,
  dBm or dB SPL.
- Done: Live shows the newest samples while they are recorded, with the average and the highest since it began; Compare
  keeps a trace to compare others with.
- Done: the frequency under the pointer is marked on spectrogram lanes, and that of a lane on the spectrum; a selection
  on a spectrogram means the series it was computed from (`frequency.rs`).
- Tests: `sw_timeline_ui/tests/it/spectrum_chart.rs` (a picture of each state), `sw_timeline_ui/tests/it/spectrum.rs` (the tone's peak, clearing, Hold; the snapshot `spectrum_of_span`),
  `sw_sound_import_testkit/tests/it/spectrum.rs` (a span read in part).
