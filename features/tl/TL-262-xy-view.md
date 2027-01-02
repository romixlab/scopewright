---
id: TL-262
title: XY view
status: done
related: [TL-307, TL-367, TL-383]
summary: An XY view beside the timeline draws two series channels on one clock as x and y, linked to its cursor and selection.
code:
  - crates/domain/sw_jobs/src/xy.rs
  - crates/ui/sw_timeline_ui/src/xy.rs
  - crates/ui/sw_timeline_ui/src/xy_look.rs
  - crates/ui/sw_linked_ui/src/live.rs
  - crates/commands/sw_layout_commands/src/xy.rs
  - crates/contracts/sw_layouts_api/src/xy.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/xy.rs
  - crates/ui/sw_timeline_ui/tests/it/live.rs
  - crates/tests/sw_commands_tests/tests/it/analyses.rs
  - crates/tests/sw_commands_tests/tests/it/xy.rs
agents:
  area: views
  can: Draw two channels against each other as an XY view, also with the light of a CRT.
  reach: [layouts.open_widget#xy-view, layouts.set_xy_tube, layouts.set_xy_grid, layouts.set_xy_screen, layouts.set_xy_selection]
  words: [Lissajous, phosphor, oscilloscope]
---

A widget beside the timeline that draws two series channels as x and y, on eventfull's `XyView`, linked to the timeline's
cursor and selection; opened and closed by command.

- Done: a series lane's menu offers Analyse ▸ XY with ▸ each other channel on its clock, such as a stereo sound's
  right or a series made by an operator (TL-307, `sw_jobs/src/xy.rs`). It opens the widget bound to `WidgetSource::Pair` with `layouts.open_widget`.
- Done: its channels have the names of their lanes, so two results of one kind tell which input each is of.
- Done: it draws the runs of its two lanes that the selection covers, of several the one with the most of it. Before the
  first selection it draws the runs it was opened on; a cleared selection, or one of other lanes, keeps the last
  (`sw_jobs::xy::pair_over`). Test: `sw_timeline_ui/tests/it/any_series.rs`.
- Done: a view without a pair, one saved in a form no longer read, or one whose path does not read says why and offers
  Remove (`sw_panels/src/closing.rs`). Test: `scopewright/tests/it/project_layout.rs`.
- Done: the view reads tracks on the session's clock or a file's, placed on the session's. While the run records it
  reads each frame only the samples new since the last (eventfull TL-271). A long run is read over several frames, up
  to a limit (TL-367).
- Done: the store wakes the view's own window as its run grows, so it follows a recording at the display's rate, alone in
  an OS window too, and draws nothing at rest (`sw_linked_ui/src/live.rs`). Tests: `sw_timeline_ui/tests/it/live.rs`,
  `sw_window_tests/tests/it/apart.rs`.
- Done: its cursor plays on at the display's rate with the timeline hidden, by the sound's clock where a lane is heard
  (eventfull API-1). Tests: `sw_timeline_ui/tests/it/popped_out.rs`, `sw_window_tests/tests/it/apart.rs`.
- Done: the Phosphor switch on the view draws the path as light on a CRT's phosphor (eventfull TL-329). It
  glows for 100 µs to for ever, as picked beside the switch. The look is saved with the view, so each project keeps its own; without wgpu the switch is
  off and says why.
- Done: a menu beside the switch chooses the tube: P1, P3, P4, P7, P11, P31, P39 or the path's own colour. Another
  chooses the grid under the path and its strength (eventfull TL-355). A tube brings its own persistence and, on the light theme, its
  own dark screen. A tube or grid of a later version opens as the default.
- Done: the Screen menu chooses the ground apart from the tube, for lines too: as the tube, the theme's, black or a real
  tube's face behind clear glass or a filter, each with 0 to 100 % of glass over it (eventfull TL-361). The Selection
  switch hides the outline of the timeline's selection on the path; the selection and the runs drawn stay.
- Done: `layouts.set_xy_tube`, `layouts.set_xy_grid`, `layouts.set_xy_screen` and `layouts.set_xy_selection` set them on
  every open view of a pair, for agents too. A view
  the window has not opened yet gets them as it opens. A choice on a view stays on that view.
- An axis takes a field of any track, such as a value of a device recorded as events (TL-383). The view is still opened
  from a pair of series.
- Missing: opening the view on two values of a device, without a pair of series first.
- Tests: `sw_timeline_ui/tests/it/xy.rs` (a stereo clip draws a circle, a click moves the cursor, the look comes back, commands
  change it), `src/xy_look.rs` (what is saved), `sw_commands_tests/tests/it/xy.rs`, `analyses.rs` and `layouts.rs`.
