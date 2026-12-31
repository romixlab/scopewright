---
id: REC-21
title: One panel in place of two
status: done
summary: The Record panel replaces the Sources panel and the audio panel on the Devices page.
code:
  - crates/product/scopewright/src/record_panel.rs
  - crates/product/scopewright/src/window/recording.rs
  - crates/ui/sw_audio_in_ui/src/widget.rs
tests:
  - crates/product/scopewright/tests/it/record_panel.rs
  - crates/product/scopewright/tests/it/audio_input.rs
  - crates/product/scopewright/tests/it/pages.rs
related: [REC-1, REC-20, DEV-20]
agents:
  inside: which panel replaced which
---

- A saved layout with one of the old tiles opens the Record panel in its place.
- Nothing the two panels show is lost, except "No notices" and PipeWire as a warning.
