---
id: TL-317
title: Lane menu panel
status: done
summary: Analyses are tiles in the lane's menu, and a result's settings stay open as sliders and choices.
related: [TL-249, TL-305]
code:
  - crates/ui/sw_timeline_ui/src/lane_entries.rs
  - crates/domain/sw_jobs/src/offers.rs
tests:
  - crates/ui/sw_timeline_ui/src/lane_entries.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
  - crates/ui/sw_timeline_ui/tests/it/bursts.rs
  - crates/ui/sw_timeline_ui/tests/it/rate.rs
agents:
  inside: the look of a lane's menu
---

The panel is eventfull's (its TL-317). `lane_entries` says how it draws what `sw_jobs::offers` lists.

- The analyses and Split channels are tiles with a picture. Those for the other kind of lane fold into one line.
- A result's settings are a group under its name. FFT size, thresholds and times are sliders; overlap, window function,
  engine and channel are rows of choices.
- A slider starts one computation, where it is let go. An FFT size shows its frame's length beside it.
- The selection's menu keeps its lines of text and submenus.
