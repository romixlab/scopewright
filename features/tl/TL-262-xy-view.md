---
id: TL-262
title: XY view
status: done
summary: An XY view beside the timeline draws two series channels of one run as x and y, linked to its cursor and selection.
code:
  - crates/domain/sw_jobs/src/xy.rs
  - crates/ui/sw_timeline_ui/src/xy.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/xy.rs
  - crates/domain/sw_commands/tests/it/analyses.rs
---

A widget beside the timeline that draws two series channels of one run as x and y, on eventfull's `XyView`, linked to
the timeline's cursor and selection; opened and closed by command.

- Done: a series lane's menu offers Analyse ▸ XY with ▸ each other channel of its run, such as a stereo sound's
  right (`sw_jobs/src/xy.rs`). It opens the widget bound to `WidgetSource::Pair` with `layouts.open_widget`.
- Done: the view reads tracks on the session's clock or a file's, placed on the session's. While the run records it
  reads each frame only the samples new since the last (eventfull TL-271), and refuses a channel of more than
  `SAMPLES_MAX` samples (`sw_timeline_ui/src/xy.rs`).
- Tests: `sw_timeline_ui/tests/it/xy.rs` (a stereo clip draws a circle, a click moves the cursor),
  `sw_commands/tests/it/analyses.rs` and `layouts.rs`.
