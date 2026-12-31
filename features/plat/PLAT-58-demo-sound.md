---
id: PLAT-58
title: Demo sound
status: done
summary: "Scene 3 records a 6 s sound: noise whose loudness follows the letters."
code:
  - crates/domain/sw_demo/src/synth.rs
  - crates/domain/sw_demo/src/wordmark.rs
  - crates/domain/sw_demo/src/scene/sound.rs
related: [TL-10]
agents:
  inside: a scene of the demo, told by PLAT-60
---

Then its spectrogram (TL-10), computed as the app computes one, paints the wordmark in 2 s. The sound is an inverse STFT
of the wordmark's outline rasterized (`crates/domain/sw_demo/src/synth.rs`, `wordmark.rs`, `scene/sound.rs`).
