---
id: TL-248
title: A lane's info window has a compact header
status: done
summary: The i button on a lane opened a window with a large title.
agents:
  inside: the look of a lane's info window
---

eventfull draws it with vhrd_egui's `ve_theme::window::Window` now (its TL-143, tested there by
`an_info_window_has_the_compact_header`); it came with eventfull next 57cf2a6.
