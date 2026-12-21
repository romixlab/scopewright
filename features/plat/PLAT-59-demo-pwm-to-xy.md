---
id: PLAT-59
title: Demo PWM to XY
status: done
summary: Scene 4 records two PWM lanes at a 10 kHz carrier for 8 s, each with its output through a 100 Hz low-pass under it.
code:
  - crates/domain/sw_demo/src/pen.rs
  - crates/domain/sw_demo/src/scene/pwm.rs
  - crates/ui/sw_timeline_ui/src/demo.rs
related: [TL-262]
---

The duties follow the wordmark's outline at constant speed, so an XY tile (TL-262) beside the lanes traces the word.
Then the view zooms into 8 carrier periods (`crates/domain/sw_demo/src/pen.rs`, `pwm.rs`, `scene/pwm.rs`; the tile in
`crates/ui/sw_timeline_ui/src/demo.rs`).
