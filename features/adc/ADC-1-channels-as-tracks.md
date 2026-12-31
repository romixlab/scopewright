---
id: ADC-1
title: Channels as tracks
status: wip
summary: Each ADC channel of a device records as a track on the timeline.
code:
  - crates/domain/sw_adc/src/channels.rs
  - crates/domain/sw_adc/src/converter.rs
  - crates/domain/sw_adc/src/polling.rs
  - crates/domain/sw_adc/src/tracks.rs
  - crates/domain/sw_recording/src/record/mod.rs
  - crates/domain/sw_recording/src/sources.rs
  - crates/domain/sw_devices/src/streams.rs
tests:
  - crates/domain/sw_adc/tests/it/converter.rs
  - crates/domain/sw_adc/tests/it/edges.rs
  - crates/tests/sw_commands_tests/tests/it/adc.rs
agents:
  area: record
  can: Record the ADC channels of a device as tracks in volts, each read again and again.
  reach: [capture.record, session.sources.list]
  lacks: A recording of every source leaves the channels out, so name them.
  words: [analog, voltage, converter, oscilloscope]
---

- Done: each channel of a converter at the root of a device's API is a source, `adc.vdda`, listed beside the device's
  streams. A channel whose unit is not a volt, an ampere, a kelvin or a plain ratio is counted as left out.
- Done: a channel is read again and again while it is observed, at the rate the observer asks for, 10 times a second
  without one. A late reading skips the ones it missed; a reading that fails leaves a gap.
- Done: the edges of a pin (GPIO-2) open for a recording, rising and falling; a stream whose arguments are a person's
  choice stays blocked.
- Done: channels and pin edges record when they are named. A recording of every source leaves them out.
- Done: each run carries the API of `sw_adc::tracks`, so a tape of channels tells its units to any reader.
- Done: the lane, its card and `capture.ask` read a channel in its unit, in older projects too. The track names no type:
  its path in the run's API tells it (eventfull TL-93).
- Done: the setting `session.adc_read_every_ms` says how often a channel is read while it records, 100 ms by default,
  1 ms at least. A recording takes it as it starts.
- Done: the channels of a converter share the group `adc` on the timeline, each a graph in its own unit (TL-378). The
  converters of two devices share it too; the name of each lane says its device.
