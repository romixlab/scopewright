---
id: TL-4
title: Recording goes on when a device returns
status: wip
summary: A stream that ends while it is recorded is opened again once its device is back, with a gap on its track.
code:
  - crates/domain/sw_device_capture/src/record/kept.rs
  - crates/domain/sw_device_capture/src/record/mod.rs
  - crates/domain/sw_recording/src/record/reopen.rs
  - crates/domain/sw_recording/src/state/waits.rs
  - crates/ui/sw_record_ui/src/trouble/stuck.rs
  - crates/ui/sw_timeline_ui/src/stuck.rs
tests:
  - crates/domain/sw_capture/tests/it/recorder.rs
  - crates/tests/sw_commands_tests/tests/it/reconnect.rs
  - crates/ui/sw_record_ui/tests/it/stuck.rs
  - crates/ui/sw_timeline_ui/tests/it/live_light.rs
agents:
  inside: REC-19 tells how a recording goes on after an unplug
---

- Done: the stream is opened again when the device comes back under its role with the same API and, where known, the
  same serial number. Another device under the role is not recorded. A stream the device ended itself waits for the
  device to come back. One that does not open in 5 tries leaves a failed job in `session.jobs.list` with the reason.
- Such a recording says on its lane's head and in the Sources panel when it stopped and why, until its device leaves.
  "Record on" there, or `session.inputs.record_on`, tries again onto the same tracks. `session.inputs.list` tells it as
  `stuck`. A sound card is tried as long as it is there, so it never gives up.
- The value of a state track is unknown from the loss to its next value, also when the recording stops meanwhile
  (`sw_device_capture/src/record/mod.rs` `Lane::lost`).
- A gap up to the first live item after a resume is not marked while the device still sends what it kept: the track
  would refuse those items. The log tells the loss (`record.gap_over_backfill`). An item that lies in a gap marked
  already is left out alone, and the recording goes on (`Lane::mark_live_gap`, `Lane::unless_in_gap`).
- Missing: the mark of a loss before the first live item, where kept items still come.
- Missing: what the device kept while it was away, read from where the track stopped.
