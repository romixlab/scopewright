---
id: TL-20
title: Widgets on a track
status: done
summary: A layout widget binds to a session track, as a device's widget binds to its source, such as an events track's table or histogram.
code:
  - crates/contracts/sw_api_types/src/view.rs
  - crates/foundation/sw_layouts/src/layout.rs
  - crates/commands/sw_layout_commands/src/layouts/mod.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/layouts.rs
related: [TL-18, TL-19]
agents:
  inside: how a view is bound to a track; TL-18 and TL-19 tell of the views
---

A widget of the layout is bound to a track of the session, as one of a device's is bound to its source: the table and
the histogram of an events track (TL-18, TL-19).

- Done: `layouts.open_widget` takes a `WidgetSource`, a device's source or a track; a layout file keeps the track by
  its run and id, and one written before reads as before (`sw_api_types/src/view.rs`, `sw_layouts/src/layout.rs`,
  `sw_layout_commands/src/layouts/mod.rs`). A widget kind takes either (`sw_panels::WidgetKind`, `device_source`). Tests:
  `sw_layouts/src/layout.rs`, `sw_commands_tests/tests/it/layouts.rs`.
