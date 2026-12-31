---
id: PLAT-57
title: Demo deep zoom
status: done
summary: The loop zooms into one lit pixel of scene 1's word down to single samples, and the word appears again at each level.
code:
  - crates/domain/sw_demo/src/zoom.rs
  - crates/ui/sw_timeline_ui/src/demo.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/demo.rs
agents:
  inside: a scene of the demo, told by PLAT-60
---

The column it dives into is marked as scene 1 ends. The director moves the demo's own view on the loop's time, so the
zoom pauses with the loop (`crates/domain/sw_demo/src/zoom.rs`). Each frame of a zoom sets the view at once: the camera
eases it, not the timeline's glide. Test: `sw_timeline_ui/tests/it/demo.rs`
`the_zooms_show_the_span_the_camera_says_in_every_frame`.
