---
id: REC-1
title: Record panel
status: done
summary: One panel lists every input, sound cards, ADCs, power channels and buses alike, each with its live level and its own record button.
code:
  - crates/ui/sw_record_ui/src/panel.rs
  - crates/ui/sw_record_ui/src/list.rs
  - crates/ui/sw_record_ui/src/row.rs
  - crates/ui/sw_record_ui/src/header.rs
  - crates/ui/sw_record_ui/src/model.rs
  - crates/ui/sw_record_ui/src/missing.rs
  - crates/ui/sw_record_ui/src/refusals.rs
  - crates/domain/sw_recording/src/sources/lacking.rs
  - crates/ui/sw_panels/src/unknown.rs
  - crates/commands/sw_commands/src/disk_left.rs
tests:
  - crates/ui/sw_record_ui/tests/it/list.rs
  - crates/ui/sw_record_ui/tests/it/states.rs
  - crates/ui/sw_record_ui/tests/it/missing.rs
  - crates/ui/sw_record_ui/tests/it/refused.rs
  - crates/tests/sw_commands_tests/tests/it/camera_records.rs
related: [REC-2, REC-13, REC-24, DEV-19, DEV-20]
agents:
  area: record
  can: Open the Record panel, which lists every input with its level and record button.
  reach: [window]
  words: [panel]
---

- Record and Stop come first in the panel and stay in view while the inputs scroll. In a panel too low for them and a row, they scroll too. When Record is off, the reason stands beside it.
- Several inputs have a tick each and one Record button that starts the ticked ones together. A round button on each input starts or stops that input at any time.
- A Stop also stops the inputs that were asked for and are still opening.
- One input has no ticks and one Record button. Ticks and round buttons come with the second input.
- A row shows the input's name, its state in a word, its rate and bits, its level per channel with a tick beside each, and the length and size during and after a recording.
- The states are: live, recording, not listening, held, waiting for it, not connected, not on this device.
- When some of the ticked inputs do not open, the others record. A notice says how many record and names each other one with the reason; when none opens it says so.
- An input that its device lists and does not have cannot be ticked until the device is connected again. A busy input, or one that did not answer, keeps its tick.
- Inputs are grouped by device, with the device's name as the heading. With one input it is the name's tooltip.
- Devices fold and stay folded. A ticked input stays visible under a folded device.
- A fold "Settings and states" at the end of each device holds its settings and states as sources.
- The tooltip of the length tells the recording's number and its samples.
- The title shows the disk space left. The time that fits stands beside the rate and bits.
- Preview or recording connects the device, so Connect is no step of its own.
- What went wrong scrolls with the inputs, so it never pushes them out of reach.
- The parts of a device's API that the app does not know are one line at the end of the list. It unfolds to every part, with the reason once.
