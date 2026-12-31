---
id: REC-20
title: Ways into the Record panel
status: done
summary: The start page, the bottom bar, a track's menu, the palette and the card on Devices open the panel at the right input.
code:
  - crates/product/scopewright/src/window/recording.rs
  - crates/product/scopewright/src/record.rs
  - crates/product/scopewright/src/inputs.rs
  - crates/ui/sw_devices_ui/src/sound.rs
  - crates/ui/sw_timeline_ui/src/lane_entries.rs
tests:
  - crates/product/scopewright/tests/it/ways_in.rs
  - crates/product/scopewright/tests/it/transport.rs
related: [REC-1, DEV-20]
agents:
  inside: where the window offers the Record panel
---

- None of them starts a recording. Record on the card on Devices connects the device and opens the panel at its input.
- The bottom bar's round button is grey while nothing records and red while something does.
- The start page offers "Record an input".
