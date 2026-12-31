---
id: PLAT-64
title: Demo run ends with its recording
status: done
summary: A demo scene's run ends with its last sample once the scene stops recording, so no lane holds its last value past it.
code:
  - crates/domain/sw_demo/src/director.rs
  - crates/ui/sw_timeline_ui/src/demo.rs
tests:
  - crates/domain/sw_demo/tests/it/main.rs
agents:
  inside: how a scene of the demo ends
---

A scene's run reaches the scene's time only while the scene records, then ends with its last sample, so no lane holds
its last value past it (`Director::run_end` in `crates/domain/sw_demo/src/director.rs`, used in
`crates/ui/sw_timeline_ui/src/demo.rs`).

- Tests: `sw_demo/tests/it/main.rs` (the bits scene's run ends with the word); the `demo_word` snapshot.
