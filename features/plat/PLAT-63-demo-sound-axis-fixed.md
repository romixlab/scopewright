---
id: PLAT-63
title: Demo sound axis fixed
status: done
summary: The demo's sound lane stays at -1..1 and the filtered PWM outputs at 0..1 for the whole scene, with no widening marks.
code:
  - crates/ui/sw_timeline_ui/src/demo.rs
agents:
  inside: how a scene of the demo is drawn
---

The demo's sound lane stands at -1..1 and the filtered PWM outputs at 0..1 (`RangeRule::Bounds`) from before the first
sample to the end of the scene, with no widening marks (`crates/ui/sw_timeline_ui/src/demo.rs`).
