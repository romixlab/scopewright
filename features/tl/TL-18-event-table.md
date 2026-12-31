---
id: TL-18
title: Event table
status: done
summary: An event table lists any events track's events, a row each with its decoder's fields, linked to the timeline.
code:
  - crates/ui/sw_timeline_ui/src/table.rs
  - crates/ui/sw_timeline_ui/src/live.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/views.rs
  - crates/ui/sw_timeline_ui/tests/it/live.rs
agents:
  area: views
  can: Open a table of a track's events, a row each with their fields.
  reach: [layouts.open_widget#event-table]
  words: [rows, list]
---

Event table of any events track, from eventfull's table (its AX-1): a row per event with the fields its decoder gives,
in a widget of the layout linked to the timeline. A click on a row selects its event, a double-click zooms to it, and
hover marks both ways.

- Done: an events lane's menu offers Analyse ▸ Table, which opens the widget with `layouts.open_widget` bound to
  the track; an agent opens it the same way. The table is read a share of rows per frame and again as the track
  grows. The timeline and every table and histogram share one view context per clock (`sw_timeline_ui/src/table.rs`,
  `linked.rs`). A burst's cells are its features, a UART chunk's its text, length and line errors, an I2C call's
  its facts (`burst.rs`, `uart.rs`, `i2c.rs`). A column's head says on hover what it measures: the times and a
  burst's features, energy in FS²·s (`Describe::about`, from eventfull's `burst_about`). Tests: `sw_timeline_ui/tests/it/views.rs` on a bursts lane and a
  UART's `rx` lane.
- Done: the store wakes the table's own window as events are sealed; at rest it asks for no frame (`live.rs`).
