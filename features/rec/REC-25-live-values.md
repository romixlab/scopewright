---
id: REC-25
title: Live values without a recording
status: done
summary: The values the open panels follow lie on tracks in memory for about 2 min, bounded by a setting, and are never saved.
code:
  - crates/domain/sw_live
  - crates/commands/sw_commands/src/live.rs
  - crates/foundation/sw_settings/src/live.rs
tests:
  - crates/domain/sw_live/tests/it/main.rs
  - crates/tests/sw_live_testkit/src/lib.rs
related: [TL-379, PWR-2, REC-26]
agents:
  inside: how the panels keep their live values
---

Each open project has one store in memory for them, on its session's clock. The setting `live.memory` bounds it, 32 MiB by
default, taken only as values come; past it the oldest go. The default holds at least 2 min of 64 values read 20 times a second.

- A panel gives each value it follows to the store, so the device is not asked twice. Of several panels that follow one
  value, the one that asked for the shortest time between two values writes it; one that draws no frame for 1 s gives way.
- A property that the device does not let be observed has a track too, of what its panel reads again and again.
- A lost link and lost updates leave a gap. A device that restarts goes on after a gap.
- At most 256 values are followed at once.
- A recording starts when Record is pressed, without the values already here.
