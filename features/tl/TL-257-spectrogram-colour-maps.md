---
id: TL-257
title: Spectrogram colour maps
status: done
summary: A spectrogram lane's menu offers colour maps instead of a lane colour, kept with the lane's settings in the layout.
agents:
  area: views
  can: Choose the colour map and the levels of a spectrogram's lane.
  reach: [window]
  words: [colours, contrast, viridis]
---

A spectrogram lane's menu shows no lane colour, which a heat map does not draw; it offers colour maps instead (the
theme's, magma, red-purple, viridis, inferno, plasma, cividis, grey), kept with the lane's settings in the layout.
eventfull's TL-258 (`widget/lane_menu.rs`, `LaneDef::heat_map`). Test: the same, with the snapshots
`spectrogram_lane_menu` and `spectrogram_viridis`.
