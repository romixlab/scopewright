---
id: DATA-18
title: Bands and regions in a plot
status: done
summary: Places, regions and bands are drawn on the axis across of a plot, moved, resized and removed, with undo.
code:
  - crates/ui/sw_data_ui/src/plot/drawn
tests:
  - crates/ui/sw_data_ui/src/plot/drawn
  - crates/ui/sw_data_ui/tests/it/drawn.rs
related: [DATA-5, DATA-16, DATA-17, DATA-20]
agents:
  area: data
  can: Draw bands and regions for a step on the plot, move and resize them.
  reach: [window]
  words: [peak, region of interest]
---

- Handles in a rail along the upper edge of the area, and one for the height of the chosen band. Elsewhere the plot keeps
  pan, box, click and double-click, and the wheel zooms over a handle too.
- Buttons, a list with Remove all, fields with the unit of the axis under the chart, a context menu, the keyboard, and an undo
  apart from the project's.
- What was drawn on an axis of another unit is not drawn, and the plot says why.
- `PlotView::draw_on` and `PlotView::drawn` serve any setting that says it is drawn. `DrawnFields` has the same buttons and
  fields where there is no plot.
