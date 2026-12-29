---
id: DATA-5
title: Plots of tables
status: wip
summary: Any column plots against any other, linear or log, with a second axis and other tables underneath.
code:
  - crates/ui/sw_data_ui/src/plot
tests:
  - crates/ui/sw_data_ui/tests/it/plot.rs
related: [DATA-4, DATA-10, FILE-15]
---

The model and its layout are DATA-3 of eventfull.

- Done: zoom, log axes, a second axis, error bars, other tables underneath, rows picked by a box.
- Done: numbers by the length of an axis with one prefix, fine lines that a button turns off for every plot, a card for
  the row under the pointer, the wheel by the timeline's preset. The plain wheel over an axis zooms that one.
- Done: drawn on the chart core of vhrd_egui (`ve_chart`), so the keyboard reads the marks and a key pins their cards.
- Done: a picture of the plot goes out through the export window, with the conditions and the recipe of its table (FILE-15).
- Done: the names of the curves and the fields of what is drawn go on in the next line in a narrow tile.
- Left: the page opens it, once the project's store answers the commands of the area `data`.
