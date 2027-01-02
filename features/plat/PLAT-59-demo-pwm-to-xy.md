---
id: PLAT-59
title: Demo PWM to XY
status: done
summary: Scene 4 records two PWM lanes at a 10 kHz carrier for 8 s, each with its output through a 100 Hz low-pass under it.
code:
  - crates/domain/sw_demo/src/pen.rs
  - crates/domain/sw_demo/src/scene/pwm.rs
  - crates/ui/sw_timeline_ui/src/demo.rs
  - crates/ui/sw_timeline_ui/src/demo_xy.rs
  - crates/product/scopewright/src/window.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/demo.rs
  - crates/product/scopewright/tests/it/demo_tiles.rs
related: [TL-262]
agents:
  inside: a scene of the demo, told by PLAT-60
---

The duties follow the wordmark's outline at constant speed, so an XY tile (TL-262) beside the lanes traces the word.
Then the view zooms into 8 carrier periods (`crates/domain/sw_demo/src/pen.rs`, `pwm.rs`, `scene/pwm.rs`).

The XY tile is a tile of the window like any other (`DemoXyWidget` in `crates/ui/sw_timeline_ui/src/demo_xy.rs`). The
window opens it beside the person's tiles as the scene begins and closes it with the scene (`Window::follow_demo`). The
timeline stays in front. One closed by the person stays closed until the next loop. No saved layout holds it.
It draws the word as a P31 oscilloscope would: behind a blue filter and glass, over a grid of dots, its light kept for ever and
no selection outlined (TL-262, `Look::DEMO` in `crates/ui/sw_timeline_ui/src/xy_look.rs`).
