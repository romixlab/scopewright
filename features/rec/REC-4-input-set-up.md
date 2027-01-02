---
id: REC-4
title: Set up of an input
status: done
summary: "Set up holds what an input can be told before a recording: its name, its channels, its note and what its kind adds."
code:
  - crates/ui/sw_record_ui/src/setup.rs
  - crates/ui/sw_record_ui/src/parts.rs
  - crates/commands/sw_commands/src/source_names.rs
tests:
  - crates/ui/sw_record_ui/tests/it/setup.rs
  - crates/tests/sw_commands_tests/tests/it/sound_card.rs
related: [REC-1, REC-5, REC-9]
agents:
  area: record
  can: Name the device of an input; the name shows in lists and on its tracks.
  reach: [hub.label]
  words: [rename, label]
---

- The name is edited here and shows in the list, on the tracks and on the Devices page. The role stands in Technical details as "Known as".
- A rate choice shows in the same row for a sound card and for an ADC that offers one.
- A sound card's note is kept with each recording. No command keeps one for another input.
- While the input records, what a recording fixes is off and says why.
- What a kind of input adds comes through `InputParts`, so the panel does not depend on the sound card's crate.
