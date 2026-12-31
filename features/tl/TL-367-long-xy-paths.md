---
id: TL-367
title: Long XY paths
status: done
related: [TL-262]
summary: An XY view reads a long run a step a frame and draws at most as many samples as a setting lets it.
code:
  - crates/foundation/sw_settings/src/timeline.rs
  - crates/ui/sw_field_views_ui/src/xy_read.rs
  - crates/ui/sw_timeline_ui/src/xy.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/xy_long.rs
  - crates/ui/sw_timeline_ui/tests/it/pictures.rs
  - crates/product/scopewright/tests/it/settings.rs
agents:
  inside: how a long XY path is read; TL-262 tells of the view
---

- Done: a view reads at most 32 768 samples of each channel a frame and says how much of the path it has (eventfull
  TL-374). Light that fades, light kept for ever and lines then show every sample.
- Done: `timeline.xy_samples_max` is the most samples a view draws, 1000 to 200 000 000, 8 000 000 by default. That is
  40 s at 192 kHz.
- Done: a view of a longer run draws its first samples and says how many of how many, and which setting raises it. Once
  raised, in any window, it reads on from there.
- Done: a picture of the view (TL-61) waits until the whole path is drawn; its entry is off while the path is read.
- Limit: a path takes about 20 bytes of memory a sample, and twice that on a file's own clock, which is placed on the
  session's.
