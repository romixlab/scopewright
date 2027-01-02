---
id: TL-390
title: Play slower than real time
status: wip
summary: The speed menu and Shift+J play a recording without sound at 1/2 and less, down to 1 ns of data per second.
code:
  - crates/ui/sw_timeline_ui/src/transport/speeds.rs
  - crates/ui/sw_timeline_ui/src/transport/bar.rs
  - crates/ui/sw_script_track_ui/src/play.rs
tests:
  - crates/ui/sw_timeline_ui/src/transport/speeds.rs
related: [TL-286]
---

- The speed is an exact ratio of eventfull (TL-397 there), shown as `1/2×` or as data per second.
- Where a track sounds, the player gives whole speeds alone: the slow ones are off and say why.
- Open: sound left silent or stretched below real time, scripts on the timeline started at slow speeds, the exact ratio in
  `view.set_play` and `view.play`.
