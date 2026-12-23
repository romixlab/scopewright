---
id: TL-262
title: XY view
status: done
related: [TL-307]
summary: An XY view beside the timeline draws two series channels on one clock as x and y, linked to its cursor and selection.
code:
  - crates/domain/sw_jobs/src/xy.rs
  - crates/ui/sw_timeline_ui/src/xy.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/xy.rs
  - crates/domain/sw_commands/tests/it/analyses.rs
---

A widget beside the timeline that draws two series channels as x and y, on eventfull's `XyView`, linked to the timeline's
cursor and selection; opened and closed by command.

- Done: a series lane's menu offers Analyse ▸ XY with ▸ each other channel on its clock, such as a stereo sound's
  right or a series made by an operator (TL-307, `sw_jobs/src/xy.rs`). It opens the widget bound to `WidgetSource::Pair` with `layouts.open_widget`.
- Done: it draws the runs of its two lanes that the selection covers, of several the one with the most of it. Before the
  first selection it draws the runs it was opened on; a cleared selection, or one of other lanes, keeps the last
  (`sw_jobs::xy::pair_over`). Test: `sw_timeline_ui/tests/it/any_series.rs`.
- Done: a view without a pair, one saved in a form no longer read, or one whose path does not read says why and offers
  Remove (`sw_panels/src/closing.rs`). Test: `scopewright/tests/it/project_layout.rs`.
- Done: the view reads tracks on the session's clock or a file's, placed on the session's. While the run records it
  reads each frame only the samples new since the last (eventfull TL-271), and refuses a channel of more than
  `SAMPLES_MAX` samples (`sw_timeline_ui/src/xy.rs`).
- Done: the Phosphor switch on the view draws the path as light on a CRT's phosphor (eventfull TL-329). It
  glows for 100 µs to for ever, as picked beside the switch. The look is saved with the view, so each project keeps its own; without wgpu the switch is
  off and says why.
- Tests: `sw_timeline_ui/tests/it/xy.rs` (a stereo clip draws a circle, a click moves the cursor, the look comes back),
  `sw_commands/tests/it/analyses.rs` and `layouts.rs`.
