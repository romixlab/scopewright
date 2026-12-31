---
id: CAN-2
title: CAN frame track
status: done
summary: CAN frames as an events track with ID, flags and payload; the domain half of CAN-1.
code:
  - crates/domain/sw_can/src/describe.rs
  - crates/domain/sw_can/src/wire.rs
  - crates/domain/sw_can/src/track.rs
related: [CAN-1]
agents:
  area: can
  can: Keep the frames of a bus with identifiers in a range as a lane of their own.
  reach: [session.analyses.start#Filter]
  words: [id, filter, select]
---

- Done: a received frame (`ww_can_bus::RxFrame`) is told as its identifier and data in hex, classed data, remote or
  FD; its fields are `id`, `extended`, `length`, `data` and `kind` (`crates/domain/sw_can/src/describe.rs`).
- Done: a classic frame's length on the bus, its stuff bits counted, and its time at a bit rate
  (`crates/domain/sw_can/src/wire.rs`).
- Done: the app-made frame track's shape: label `CAN`, a `bus` dimension, a span per frame, its items named by
  `ww_can_bus`'s version and API bundle. A run of `carrying_frames` carries that bundle, so a filter reads a frame's
  fields without the crate (`crates/domain/sw_can/src/track.rs`, `Captures::carrying` in `sw_capture`; unit test
  `a_frame_track_names_the_bundle_its_run_carries`).
