---
id: TL-305
title: Lane menu applicability
status: done
summary: A lane's Analyse and Operators menus grey the entries its kind does not take, with the reason on hover.
related: [TL-249, TL-283, TL-317]
code:
  - crates/domain/sw_jobs/src/offers.rs
  - crates/domain/sw_jobs/src/xy.rs
  - crates/domain/sw_jobs/src/operator.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
agents:
  inside: which entries of a lane's menu are off
---

Every lane lists the same entries, so a person sees what exists and which lane takes it. The menu folds those for
the other kind of lane into one line (TL-317).

- A sound takes Spectrogram and Spectrum, a series Bursts and XY with, an events track Rate, Filter, Heat map, Table
  and Histogram. Split channels takes a series of several channels.
- Analyse span lists only what the selected tracks take, as before.
- The settings of the lane itself (Draw as, digits, channels) are eventfull's lane menu, its TL-298.
