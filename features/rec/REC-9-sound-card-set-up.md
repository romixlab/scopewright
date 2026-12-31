---
id: REC-9
title: Set up of a sound card
status: done
summary: A sound card adds its rate and bits and how its inputs are set on the device itself.
code:
  - crates/ui/sw_audio_in_ui/src/hardware.rs
  - crates/ui/sw_audio_in_ui/src/view.rs
tests:
  - crates/ui/sw_audio_in_ui/tests/it/set_up.rs
related: [REC-4, REC-14, DEV-19]
agents:
  inside: REC-17 tells how to set the rate and bits
---

- Rate and bits are chosen apart. Only what the card takes is on; the rest shows with its reason.
- The container and the channel mask stand at the top of Technical details.
- "On the device itself" holds the input's kind, the knob, +48 V, the pad and the note. They go into each recording. While the input records they are off; a change counts from the next one.
- The time that fits on the disk stands beside the rate and bits.
