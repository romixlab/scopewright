---
id: TL-375
title: Charts of recorded tracks
status: wip
summary: A tile beside the timeline draws messages, the load of a bus or the timing and spectrum of a signal from a lane, linked both ways.
related: [AI-43, TL-10, TL-18, TL-291]
code:
  - crates/domain/sw_chart_tracks
  - crates/domain/sw_chart_board
  - crates/ui/sw_chart_ui
  - crates/domain/sw_charts/src/tiles.rs
  - crates/domain/sw_jobs/src/charts.rs
tests:
  - crates/domain/sw_chart_tracks/tests/it
  - crates/ui/sw_chart_ui/tests/it
  - crates/tests/sw_commands_tests/tests/it/chart_tiles.rs
  - crates/product/scopewright/tests/it/charts.rs
---

One tile for every kind of chart. It says what it reads, over which span and what is missing.

- Done: message ladder, answer times and bus load. Presets know the fields of I2C, CAN, UART and USB PD items; other items
  need their fields named by `charts.open`.
- Done: the chart is computed on the session's pool for blocking work, can be stopped, and goes on as its recording grows.
- Done: a click on a mark selects its item on the timeline, an item selected there is ringed, a span selected there is the
  span of the chart. The Linked switch turns this off.
- Done: Analyse ▸ Charts on a lane, the open-widget menu and the palette open it; `charts.open`, `charts.set` and
  `charts.tiles` do so for an agent. The tile is saved in the layout as a versioned document (`sw_chart_tracks/src/spec.rs`).
- Done: edge timing and bathtub, from the samples of a lane or from items that are instants; the eye from samples, its
  clock recovered, given or from a clock line, with a mask in the unit of the lane. A click on a hit selects its bit.
- Done: constellation, spectrum against a mask and waterfall, from complex samples, from two channels that are I and Q, or,
  but for the constellation, from one real channel. The spectrum of the row under the pointer is drawn above the waterfall;
  a click on a cell or a symbol selects its time.
- Limits, said in the tile: the lanes of one chart share one clock; bus load counts what was not recorded as free; a chart
  of timing holds 4,000,000 samples and 1,000,000 edges; an eye is of the longest stretch without a gap,
  as is a constellation, of 50,000 symbols at most, whose symbol time is taken as exact and whose carrier is not tracked.
- Left: Smith chart and S-parameters from Touchstone files.
