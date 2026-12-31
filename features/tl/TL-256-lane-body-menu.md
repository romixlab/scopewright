---
id: TL-256
title: Lane body menu
status: done
summary: A right click anywhere on a track's lane body opens the lane's menu, as on its head; over the selection the selection's menu opens instead.
tests:
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
related: [TL-257]
agents:
  inside: where a right click opens the lane's menu
---

eventfull's TL-257 (`widget/heads.rs`). Test: `sw_timeline_ui/tests/it/spectrogram.rs`
`a_right_click_on_a_spectrogram_opens_its_menu_with_colour_maps_not_a_colour`.
