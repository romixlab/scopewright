---
id: REC-2
title: Level before and during a recording
status: done
summary: Each channel of an input shows its peak, average and held level, before and during a recording, on a scale with its unit.
code:
  - crates/ui/sw_record_ui/src/meter.rs
  - crates/ui/sw_record_ui/src/meter/scale.rs
  - crates/ui/sw_record_ui/src/follow.rs
tests:
  - crates/ui/sw_record_ui/tests/it/meter.rs
  - crates/ui/sw_record_ui/tests/it/states.rs
related: [REC-1, REC-16, TL-301]
---

- Sound shows in dB below full scale, a power channel in V or A, an ADC in its unit, a bus in items a second.
- The bars move every frame. The numbers redraw 4 times a second at a fixed width.
- The number is the peak held for 3 s. The time is a setting.
- An input that does not listen shows an empty scale, never a zero.
- An input of a dongle shows its level by itself. A sound card shows it while its Preview is on or while it records (REC-13).
