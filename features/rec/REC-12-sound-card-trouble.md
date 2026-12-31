---
id: REC-12
title: Trouble of a sound card
status: done
summary: A sound card adds lines for a thread that is not realtime, system effects, a shared clock and a quirk that applies.
code:
  - crates/ui/sw_audio_in_ui/src/trouble.rs
tests:
  - crates/ui/sw_audio_in_ui/tests/it/details.rs
related: [REC-6, REC-11]
agents:
  inside: lines of the Record panel for a person
---

- A shared clock has a line only when it keeps the wanted rate from working.
- A quirk has a line only when it applies to the chosen rate and bits.
- System effects have a line only when one acts on the samples.
- PipeWire holding the card has no line.
