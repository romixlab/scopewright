---
id: PLAT-57
title: Demo deep zoom
status: done
summary: The loop zooms into one lit pixel of scene 1's word down to single samples, and the word appears again at each level.
code:
  - crates/domain/sw_demo/src/zoom.rs
---

The column it dives into is marked as scene 1 ends. The director moves the demo's own view on the loop's time, so the
zoom pauses with the loop (`crates/domain/sw_demo/src/zoom.rs`).
