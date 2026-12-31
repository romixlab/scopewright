---
id: TL-253
title: Spectrogram corner tile
status: done
summary: At some zoom levels a heat-map lane drew a block of another run's cells in one corner.
related: [TL-252]
agents:
  inside: a bug fixed in how a heat map draws
---

At some zoom levels a heat-map lane drew a block of the wrong run's cells in one corner: eventfull kept a lane's cells
per track, not per run, so a lane laid out from another run of its track drew the earlier run's. Fixed by eventfull's
TL-252 (`strip.rs`), in the eventfull pin e2b4f027.
