---
id: TL-237
title: A short sound's heat map has no contrast
status: done
summary: Since eventfull 0.109, a short sound's spectrogram heat map spanned the default -120 to 0 dB instead of its levels, washing out its colours.
agents:
  inside: a bug fixed in the colours of a heat map
---

Since eventfull 0.109 (its AX-26, TL-223) the heat map of a spectrogram of 20 s at 8 kHz spanned eventfull's default
-120 to 0 dB instead of its levels (-77 to -29 dB before), so its colours washed out.

- Done: eventfull 0.109.1 takes the range from the cells; it spans -76 to -29 dB again (`sw_timeline_ui` snapshot
  `spectrogram_track`).
