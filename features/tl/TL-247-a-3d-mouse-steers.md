---
id: TL-247
title: A 3D mouse steers the timeline and the charts
status: done
summary: A SpaceMouse's puck pans along time, scrolls lanes across it, and zooms when pushed or pulled. It moves the chart used last too.
code:
  - crates/product/scopewright/src/puck.rs
  - crates/ui/sw_panels/src/puck.rs
  - crates/ui/sw_timeline_ui/src/puck.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/puck.rs
  - crates/ui/sw_timeline_ui/tests/it/histogram_chart.rs
  - crates/ui/sw_plot_ui/tests/it/puck.rs
  - crates/ui/sw_data_ui/tests/it/kind.rs
related: [DATA-5, TL-316]
agents:
  area: views
  can: Steer the timeline and the charts with a 3D mouse.
  reach: [window]
  words: [SpaceMouse, spacenavd]
---

One timeline or chart of all windows takes it: the one clicked, scrolled over or used with the keys last in the window
with the focus. Until one was used it is the timeline's, without a timeline the first chart's. Without the device nothing
moves.

- Done: vhrd_egui's ve_spacemouse reads the socket (`scopewright/src/puck.rs`); the timeline moves by what the
  app gives it (`sw_timeline_ui/src/puck.rs`), the lanes by eventfull's `Timeline::scroll_lanes` (its TL-251).
- Done: the axes, signs, dead zone and speeds are ve_spacemouse's shared `spacemouse.toml`, on the Settings
  window's 3D mouse page with Calibrate…; Linux and macOS only.
- Done: charts pan along both axes and zoom about the pointer, or the middle, by `ChartView::steer` of vhrd_egui's
  `ve_chart_ui`: plots, maps, families, chart tiles, histograms and spectra. `sw_panels::puck` says whose turn it is and
  marks it with a line along its top where several could have it.
- A chart that is always whole (Smith, polar, triangle) keeps still, and its Whole chart button says why. The XY view
  does not take the puck.
- Tests: `sw_timeline_ui/tests/it/puck.rs`; `scopewright/src/puck.rs` drives the real client on a fake spacenavd.
