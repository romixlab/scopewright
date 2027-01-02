---
id: DEV-33
title: Observed properties
status: done
summary: Properties a device sends at each change are listed as sources, recorded as tracks and watched in the device view.
code:
  - crates/domain/sw_devices/src/streams.rs
  - crates/domain/sw_recording/src/observing.rs
  - crates/domain/sw_device_capture/src/record/mod.rs
  - crates/domain/sw_tree/src/device.rs
  - crates/ui/sw_tree_ui/src/stream.rs
tests:
  - crates/domain/sw_devices/tests/it/streams.rs
  - crates/tests/sw_commands_tests/tests/it/observed.rs
  - crates/ui/sw_tree_ui/tests/it/requests.rs
related: [DEV-5, DEV-30, PWR-2]
agents:
  area: record
  can: Record a property that a device reports at each change, such as a voltage or a state, as a track.
  reach: [session.sources.list, capture.record]
  lacks: A recording that names no sources leaves such properties out.
  words: [observe, value, log]
---

- A property marked `+observe` is a source beside the streams. `capture.record` takes it only by name; without sources
  it records the streams alone.
- A number, with a unit or without, is a series of values. Any other type is a state that holds until the next value.
- A `+batched` property is recorded sample by sample at the device's times, or at its changes when the device sends no
  samples.
- A device that grants samples and gives them no time has them recorded at their arrival.
- A device lists at most 256 properties beside its streams and a session at most 256 sources. Properties past that are
  left out, never a stream; the log says how many.
- Missed updates and a lost link leave a gap up to the next value.
- A panel follows properties with `sw_tree::device::observe`, through the gate and without a recording. Everything that
  observes one level shares one observation on the wire.
- The device view has Watch and Stop on each such property.

Not yet: a gap on a state track, which eventfull refuses today (P2555#23dec-0015); until then the last state seems to
hold over the loss, and the log warns.
