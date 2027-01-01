---
id: DATA-10
title: Limits, families and maps
status: wip
summary: A table is held to limits, compared with its family, and a grid shows as a map with cuts.
code:
  - crates/ui/sw_plot_ui/src/map
  - crates/ui/sw_plot_ui/src/family
  - crates/ui/sw_plot_ui/src/limits.rs
tests:
  - crates/ui/sw_plot_ui/tests/it/map.rs
  - crates/ui/sw_plot_ui/tests/it/family.rs
  - crates/ui/sw_plot_ui/tests/it/limits.rs
related: [DATA-4, DATA-5]
agents:
  area: data
  can: Show a grid as a map with cuts, and hold a table to limits or compare it with others.
  reach: [layouts.open_widget#data-entry, data.set, window]
  words: [heat map, tolerance, family, contour]
---

The models are DATA-4 to DATA-6 of eventfull.

- Done: a grid as a map with a scale, zoom and cuts; tables of a family in one plot or as differences to a reference.
- Done: limits as lines in the plot, marks on rows and a count.
- Done: the wheel over a map follows the timeline's preset; its zoom key zooms both axes.
- Done: drawn on the chart core of vhrd_egui (`ve_chart`), with lines of equal value and a zoom to a box.
- Done: the tables of a family are ticked in the legend of their plot, whose last line opens the look of the curves for all of
  them and the tables beyond those drawn.
- Done: the menus of a map stand at the names of its axes and of its bar of colours, the sliders in a line under it, shorter where there are many.
- Left: the limits of a project, which no table names yet.
- Left: the page opens it, once the project's store answers the commands of the area `data`.
