---
id: PLAT-60
title: Demo project
status: done
summary: The empty timeline's *Try the demo* stops the loop and opens every scene as an untitled project to explore, each scene a tape.
code:
  - crates/commands/sw_demo_commands/src/open.rs
  - crates/domain/sw_demo/src/project.rs
  - crates/ui/sw_timeline_ui/src/hints.rs
  - crates/product/scopewright/src/own_tabs.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/demo.rs
  - crates/product/scopewright/tests/it/pages.rs
  - crates/product/scopewright/tests/it/demo_loop.rs
  - crates/product/scopewright/tests/it/demo_tiles.rs
  - crates/product/scopewright/tests/it/readme.rs
media:
  - crates/product/scopewright/tests/snapshots/readme_demo.png
related: [PLAT-10, PLAT-87, SCR-13]
agents:
  area: project
  can: Open a demo project with bits, sound, PWM and CAN scenes, or a robot arm that loses an encoder step.
  reach: [session.demo, session.reset_demo]
  words: [example, sample, tour, robot arm]
---

The pretend Portwright that comes with it is PLAT-10. The robot demo, which `session.demo` opens too, is PLAT-87.

- Done: `session.demo` makes a session named Demo whose store carries the CAN frames' bundle, writes each scene
  whole on a tape of its own, one after another, then starts the spectrogram, the 8 filter lanes and the heat map as
  the caller's jobs and opens the XY view of the PWM outputs; the empty session left closes
  (`crates/commands/sw_demo_commands/src/open.rs`, `crates/domain/sw_demo/src/project.rs`; the button in
  `crates/ui/sw_timeline_ui/src/hints.rs`). Closed, its session takes the name untitled again
  (`Session::forget_name`; test `sw_commands_tests/tests/it/demo.rs`). The caller moves to it once its scenes are written, so the
  timeline opens on their span as on any project's (`Commands::runs_span`; test `scopewright/tests/it/opens_still.rs`). Its Close ends the
  loop too, so the untitled project left stays empty (test `scopewright/tests/it/demo_loop.rs`).
- Done: the demo has tiles of its own: the timeline in front and its XY view beside it. The person's tiles wait behind
  it and come back when it closes. A start after a quit within the demo goes on with them too (`Desks::show`,
  `Desks::to_resume` in `crates/product/scopewright/src/own_tabs.rs`; test `scopewright/tests/it/demo_tiles.rs`).
- Done: its XY view opens as the loop's does, a P31 oscilloscope whose light stays (PLAT-59); other projects' open as
  lines, and a look the person chose stays (`XyWidget::look` in
  `crates/ui/sw_timeline_ui/src/xy.rs`; test `scopewright/tests/it/demo_tiles.rs`).
- Done: with the setting `start.script_tour` on, it brings the loop's tour as scripts on the timeline (SCR-13; test
  `sw_commands_tests/tests/it/demo_tour.rs`).
- Done: the README shows the demo as the app opens it. The test `scopewright/tests/it/readme.rs` draws that picture and compares
  it, without the bottom bar, whose count of bytes moves with the dependencies.
