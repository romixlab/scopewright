---
id: TL-274
title: Recording keeps its device
status: done
summary: A device stream's track keeps the device it was recorded from, with product, serial, label, firmware, port and route.
code:
  - crates/domain/sw_recording/src/hub.rs
  - crates/domain/sw_device_capture/src/origin.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/record.rs
agents:
  area: record
  can: Tell which device a track was recorded from, with its serial and firmware.
  reach: [capture.ask]
  words: [origin, board]
---

A device stream's track keeps which device it was recorded from, as the bench found it when the recording began:
product, serial, label, firmware, where it was plugged in, the route.

- Done: `DeviceOrigin` from the hub's last finding (`sw_recording/src/hub.rs`, `origin`), written beside the track
  with eventfull's track origin (its CORE-200; `sw_device_capture/src/origin.rs`, `Capture::add_device`). Not part of the
  track's identity: the same stream from another board stays on its track, each run with its own device.
- Done: a lane's info window shows it as an Origin group, its head's tooltip in one line (eventfull's sheet).
- Tests: `sw_commands_tests/tests/it/record.rs` (`a_recorded_track_keeps_the_device_it_came_from`).
