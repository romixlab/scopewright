---
id: TL-304
title: Spectrogram levels setting
status: done
summary: Spectrograms start their colours at the noise floor of their data; a setting or a lane's menu picks other levels.
code:
  - crates/foundation/sw_settings/src/timeline.rs
  - crates/ui/sw_timeline_ui/src/levels.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/levels.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
  - crates/product/scopewright/tests/it/settings.rs
agents:
  inside: a setting for new spectrograms; TL-257 tells how to choose the levels of a lane
---

- Done: `timeline.spectrogram_levels` is `"60 dB"`, `"80 dB"`, `"90 dB"` or `"120 dB"` (the default): from the average
  of the quietest area up, at most that far below the top. `"quietest"` has no such limit, `"all"` hides nothing. The
  Timeline page of the Settings window shows it.
- Done: noise is dark and a signal stands out in quiet, loud and short sounds, a voltage and a live recording. The
  default was `"all"`, whose lowest level lies far below the noise. Levels a person set stay as they are.
- Done: a lane's menu names the setting as its default on hover and overrides it for that lane (eventfull TL-294).
- Done: at the default noise alone is dark, its colours 40 dB wide at least; eventfull's own 60 dB dims a loud
  recording's signal. Digital silence between sounds counts as no level (eventfull TL-367, TL-368).
- Done: while recording the range opens at once to a louder sound, else it moves slowly (eventfull TL-369).
- Done: the floor is the same whatever pace the spectrogram is computed at, and a loud moment no longer raises it over
  the noise around it (eventfull TL-371).
