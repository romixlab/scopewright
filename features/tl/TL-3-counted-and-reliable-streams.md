---
id: TL-3
title: Counted and reliable streams recorded
status: done
summary: Counted and reliable streams are recorded, on wire_weaver's positioned items.
code:
  - crates/domain/sw_devices/src/streams.rs
  - crates/domain/sw_recording/src/record/mod.rs
  - crates/domain/sw_device_capture/src/head.rs
  - crates/domain/sw_device_capture/src/record/mod.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/record.rs
related: [TL-9]
agents:
  inside: how streams with counters are recorded; TL-5 tells of recording
---

- Done: they are sources that can be recorded (`sw_devices/src/streams.rs`). `capture.record` takes their positioned
  items (`sw_recording/src/record/mod.rs`); batched streams are TL-9.
- Done: an item stands at its head time, from the device's boot where its clock was read and the item lands near
  its arrival, else from the first item's arrival; again at each new session or clock epoch
  (`sw_device_capture/src/head.rs`).
- Done: a loss the live run reports is a gap on the track up to the next item (`sw_device_capture/src/record/mod.rs`).
  Tests: `sw_commands_tests/tests/it/record.rs`.
