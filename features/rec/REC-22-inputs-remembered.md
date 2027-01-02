---
id: REC-22
title: Inputs remembered by device
status: done
summary: Name, tick, rate and bits, channels, tracks, set-up and gain choice stay with a device over restarts and projects.
code:
  - crates/domain/sw_devices/src/kept.rs
  - crates/domain/sw_recording/src/keeper.rs
  - crates/domain/sw_devices/src/sound/remembered.rs
  - crates/domain/sw_devices/src/sound/set_ups.rs
  - crates/product/scopewright/src/sound.rs
  - crates/product/scopewright/src/record_panel.rs
  - crates/ui/sw_record_ui/src/missed.rs
tests:
  - crates/domain/sw_devices/tests/it/listen.rs
  - crates/ui/sw_record_ui/tests/it/setup.rs
  - crates/domain/sw_devices/tests/it/kept.rs
  - crates/domain/sw_devices/tests/it/sound.rs
  - crates/tests/sw_commands_tests/tests/it/sound_card.rs
  - crates/product/scopewright/src/sound.rs
related: [REC-4, REC-9, REC-14]
agents:
  inside: what the app remembers of a device
---

- They belong to the device, not to the project or the port.
- `library/sources.json` keeps them, by the device's key.
- A card that does not offer the remembered rate and bits any more records at its first choice. The input's row says both.
- Set up offers the other rates and bits, and "Keep" for the ones in use. Either choice ends the warning.
- The set-up goes into each recording too.
