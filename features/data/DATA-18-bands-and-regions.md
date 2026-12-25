---
id: DATA-18
title: Bands and regions in a plot
status: wip
summary: Places, regions and bands are drawn on the axis across of a plot, moved and removed.
code:
  - crates/ui/sw_data_ui/src/plot/drawn.rs
tests:
  - crates/ui/sw_data_ui/src/plot
related: [DATA-5, DATA-16, DATA-17]
---

- Done: the values, each with the unit of its axis, apart from the drawing (`Drawn`).
- Left: handles to add, drag and remove them, by pointer and by keyboard, with undo.
- Left: the same handles for a setting of any module that says it is drawn.
