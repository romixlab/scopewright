---
id: TL-282
title: A recording card's wave trails its newest sample
status: bug
summary: While a card records, its wave can end before the newest sample while its blocks reach it.
related: [TL-279]
agents:
  inside: a bug in how a live wave draws
---

The timeline reads at most 512 B of raw samples per point of the lane (eventfull's `raw_bytes_per_px`), and samples
not sealed yet have no summary. A lane of 712 points draws 0.47 s of 96 kHz stereo past the last sealed chunk, and a
chunk holds 1.37 s. eventfull needs a summary of a live series' open frames.
