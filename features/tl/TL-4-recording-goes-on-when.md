---
id: TL-4
title: Recording goes on when a device returns
status: wip
summary: A stream that ends while it is recorded is opened again once its device is back, with a gap on its track.
code:
  - crates/domain/sw_capture/src/record/kept.rs
  - crates/domain/sw_recording/src/record/reopen.rs
tests:
  - crates/domain/sw_capture/src/record/tests.rs
  - crates/tests/sw_commands_tests/tests/it/reconnect.rs
---

- Done: the stream is opened again when the device comes back under its role with the same API and, where known, the
  same serial number. Another device under the role is not recorded. A stream the device ended itself waits for the
  device to come back. One that does not open in 5 tries leaves a failed job in `session.jobs.list` with the reason.
- The value of a state track is unknown from the loss to its next value, also when the recording stops meanwhile
  (`sw_capture/src/record/mod.rs` `Lane::lost`).
- Missing: what the device kept while it was away, read from where the track stopped.
