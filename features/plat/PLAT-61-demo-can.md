---
id: PLAT-61
title: Demo CAN
status: done
summary: The demo's CAN scene draws the word in frame densities on 8 filter tracks, which then fold into an ID heat map.
code:
  - crates/domain/sw_demo/src/can.rs
  - crates/domain/sw_demo/src/scene/can.rs
  - crates/ui/sw_timeline_ui/src/demo.rs
tests:
  - crates/domain/sw_demo/tests/it/main.rs
related: [TL-263, TL-264]
agents:
  inside: a scene of the demo, told by PLAT-60
---

A CAN bus with 8 filter tracks (TL-263) draws the word in frame densities, bursts as vertical strokes and dense runs as
horizontal ones; the filters then fold into an ID heat map (TL-264).

- Done: scene 5 records about 10,000 frames at 500 kbit/s over 6 s, a row of the word 4 identifiers, a column
  50 ms; each frame carries the letter it draws. 8 filters of 16 identifiers follow the frames live, the top lane the
  lowest, as the word's top row. Then the filter lanes fold into one heat map of frames per identifier, its axis
  falling (eventfull's TL-270) so the lowest identifiers stay on top (`crates/domain/sw_demo/src/can.rs`,
  `scene/can.rs`; the loop's lane settings in `crates/ui/sw_timeline_ui/src/demo.rs`). The filters and the heat map
  are the app's producers (`sw_producers`), which read the frames' identifiers with the app's API snapshots.
- The heat map is counted ahead of the fold, its run kept off the timeline until then (`RunOptions::kept_back`).
- Tests: `sw_demo/tests/it/main.rs` (the frames pass the filters whole, the heat map's grid is 120 by 32);
  `sw_timeline_ui/tests/it/demo.rs` (no lane stale after the scene).
