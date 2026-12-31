---
id: TL-235
title: Compact spectrogram storage
status: wip
summary: A spectrogram took 22.7 KB per step in the store, 8 times the size of its sound.
code:
  - crates/domain/sw_jobs/src/spectrogram.rs
agents:
  inside: how a spectrogram is stored
---

A spectrogram took 22.7 KB per step in the store, 774 MB for 3 min of 192 kHz sound at the default settings, 8 times its
sound. Most of it was eventfull's space overviews and per-block overhead, not the f32 values.

- Done: eventfull 0.109 (its AX-26) stores cells as levels in 0.1 dB, fft/256 bins a tile, no space overviews; a
  spectrogram takes that form by default (`sw_jobs/src/spectrogram.rs`). A project saved before keeps its recipe.
- Missing: the spectrogram settings offering the precision (f32 power, 0.01, 0.1 or 1 dB).
