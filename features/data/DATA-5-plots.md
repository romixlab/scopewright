---
id: DATA-5
title: Plots of tables
status: wip
summary: Any column plots against any other, linear or log, with a second axis and other tables underneath.
code:
  - crates/ui/sw_data_ui/src/plot
  - crates/ui/sw_data_ui/src/controls
  - crates/ui/sw_plot_curves
tests:
  - crates/ui/sw_data_ui/tests/it/plot.rs
  - crates/ui/sw_data_ui/tests/it/beside.rs
  - crates/ui/sw_plot_curves/tests/it/main.rs
related: [DATA-4, DATA-10, FILE-15]
agents:
  area: data
  can: Plot columns of a table, linear or log, with a second axis and curves of other tables.
  reach: [layouts.open_widget#data-entry, window]
  lacks: A command opens the plot; its columns are chosen by hand.
  words: [graph, curve, XY plot]
---

The model and its layout are DATA-3 of eventfull.

- Done: a table opens with the plot its roles choose. One with a name for each row, and conditions or errors beside it, opens as
  points over the names.
- Done: zoom, log axes, a second axis, error bars, other tables underneath, rows picked by a box.
- Done: numbers by the length of an axis with one prefix, fine lines that a button turns off for every plot, a card for
  the row under the pointer, the wheel by the timeline's preset. The plain wheel over an axis zooms that one.
- Done: drawn on the chart core of vhrd_egui (`ve_chart`), so the keyboard reads the marks and a key pins their cards.
- Done: a picture of the plot goes out through the export window, with the conditions and the recipe of its table (FILE-15).
- Done: "Add a curve of another table" in the plot takes a column of any table of the project on the left or the right axis.
  A table or a column in another unit is off and says why. The column across is proposed by unit, role and name, and can be
  changed. The legend names the table and hides or removes the curve; a table deleted since is named as gone.
- Done: a scale and a shift for each curve, for the looks alone: the legend, the card and the picture name them, the card has
  the true value. "Same height" and "Stack" set them for all curves of an axis, "Reset" takes them off.
- Done: the layout keeps the plot as a document of `sw_plot_curves`: a plot of eventfull has no room for curves of other
  tables, scales and shifts.
- The limits of a column whose curve is scaled or shifted are not drawn. A plot of a family, and one of a table outside the
  project in front, takes no curves of other tables.
- Done: one bar of pictures over a table, a family, a map and a chart of the sciences: the kind and the steps, what only that
  chart has, a curve more, the heights, the view, chart or rows or both, and the export. What cannot be used stays, off, with
  the reason. A narrow tile drops the texts first, then whole groups become a menu each.
- Done: the name of an axis is its menu: its columns, scale and fit. "+ Right axis" stands where no curve does.
- Done: the legend lies in the chart where no curve runs, and each name opens the menu of its curve. It moves when the curves or
  the size of the tile change, never by a zoom. Without a free place it is one button, such as "4 curves".
- Done: the numbers of what is drawn stand in a line under the chart, which scrolls where it is narrow.
- Done: the menus of tables and columns are as high as the window has room for, and a field finds a table by its path.
- Done: a 3D mouse moves the plot used last, as the wheel does; "Fit all" takes it back (TL-247).
- Left: the page opens it, once the project's store answers the commands of the area `data`.
