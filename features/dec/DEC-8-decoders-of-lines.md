---
id: DEC-8
title: Decoders of logic lines
status: wip
summary: A decoder can read lines, channels of digital lanes, cleaned of short pulses first.
code:
  - crates/contracts/sw_decode_api/src/kind.rs
  - crates/contracts/sw_items/src/lines.rs
  - crates/foundation/sw_lines/src
  - crates/domain/sw_decode/src/lines.rs
  - crates/domain/sw_decode/src/levels.rs
  - crates/domain/sw_decode/src/banked.rs
  - crates/domain/sw_attach/src/wired.rs
tests:
  - crates/foundation/sw_lines/src
  - crates/domain/sw_decode/tests/it/lines.rs
  - crates/domain/sw_decode/tests/it/banks.rs
  - crates/tests/sw_commands_tests/tests/it/level_forms.rs
  - crates/decoders/sw_decode_spi/tests/it/noise.rs
  - crates/tests/sw_commands_tests/tests/it/logic.rs
related: [DEC-1, DEC-9, SPI-1]
agents:
  inside: the common part of the decoders of digital lanes that SPI-1 and DEC-9 tell
---

- A decoder names the lines it reads. Each is a channel of one lane or of several lanes, and some may be missing.
- `session.sources.attach_lines` attaches one: a source and a channel for each line. A line that is unknown, named twice or
  missing, and a channel the lane lacks, are refused with the reason.
- Levels are 0, 1 and unknown, told as changes with their times. Time nobody recorded is a gap.
- A lane stores its levels as a series of bits, or as a bank of signals with their changes. Decoders read both through one
  reader and make the same of both. The channels of a bank are the wires of its signals, counted through.
- In a bank X, Z, U, W and `-` are unknown, L is 0 and H is 1. Changes of one tick are one change.
- No capture or import writes a bank yet: no lane of the timeline draws one, and a reader module cannot hand one over.
- Before every decoder a filter takes out pulses that are too short; the other edges keep their times. By itself the filter
  is an eighth of the usual half period of the clock, or of a bit. It can be set or turned off.
- Nothing is hidden: the lanes show what was recorded, and the track of notes counts the pulses taken out on each line.
- Fewer than 4 samples in a half period or bit are told as too slow on that track.
- A filter that was set and is no longer than a sample takes nothing out, and that is told once.
- A later piece: lines made from analog tracks with thresholds and hysteresis.
