---
id: TL-304
title: Spectrogram levels setting
status: done
summary: A setting picks the levels spectrograms show unless a lane's menu sets its own; all by default.
code:
  - crates/foundation/sw_settings/src/timeline.rs
  - crates/ui/sw_timeline_ui/src/levels.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
  - crates/product/scopewright/tests/it/settings.rs
---

- Done: `timeline.spectrogram_levels` is `"all"` (the default, nothing hidden), `"quietest"` (from the quietest area's
  average up), or `"60 dB"`, `"80 dB"`, `"90 dB"` or `"120 dB"` below the top. The Timeline page of the Settings window
  shows it.
- Done: a lane's menu names the setting as its default on hover and overrides it for that lane (eventfull TL-294).
