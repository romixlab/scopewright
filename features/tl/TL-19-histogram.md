---
id: TL-19
title: Histogram
status: done
summary: A histogram shows the distribution of a number, duration or gap of any events track's events, with log-log axes and a power-law fit.
code:
  - crates/ui/sw_timeline_ui/src/histogram.rs
  - crates/ui/sw_timeline_ui/src/histogram/
  - crates/ui/sw_timeline_ui/src/live.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/views.rs
  - crates/ui/sw_timeline_ui/tests/it/live.rs
  - crates/ui/sw_timeline_ui/tests/it/histogram_chart.rs
agents:
  area: views
  can: Open a histogram of a number, duration or gap of a track's events.
  reach: [layouts.open_widget#event-histogram]
  words: [distribution, power law]
---

Histogram of any events track, from eventfull's histogram (its AX-2): the distribution of a number the events carry, of
their durations or of the gaps between them, with log-log axes on a tick and a power-law fit. A drag across the bars
highlights their events on the timeline.

- Done: an events lane's menu offers Analyse ▸ Histogram, opened with `layouts.open_widget` bound to the track.
  The quantities offered are the numbers the track's first event lists, then duration and gap; the layout keeps
  the one chosen and the axes (`sw_timeline_ui/src/histogram.rs`). Tests: `sw_timeline_ui/tests/it/views.rs` on a
  bursts lane and a UART's `rx` lane.
- Done: the store wakes the histogram's own window as events are sealed; at rest it asks for no frame (`live.rs`).
- Done: fine lines between the numbers of the axes, whose button the layout keeps; a card for the bar under the pointer;
  the value axis zooms and moves by the timeline's wheel preset.
- Done: drawn on the shared chart core. The mean with one standard deviation about it, and the percentiles, stand over
  the bars; each has a button that the layout keeps.
- Done: the trace button puts the values against time beside the bars, on one value axis. The bar under the pointer and
  the selection shade their values across the trace.
- Done: what another view points at, selects or marks lights its bars, at most 4,096 events of it.
- Done: with the keyboard on the chart, `+` and `-` zoom and Home shows every bin. Tests: `histogram_chart.rs`.
