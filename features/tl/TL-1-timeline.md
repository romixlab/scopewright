---
id: TL-1
title: Timeline
status: done
summary: Tracks of every source on one time axis, on eventfull's store and widgets.
code:
  - crates/domain/sw_devices/src/streams.rs
  - crates/domain/sw_commands/src/record/mod.rs
  - crates/domain/sw_capture/src/record/mod.rs
  - crates/domain/sw_capture/src/stamp.rs
  - crates/domain/sw_commands/src/read
  - crates/domain/sw_reader/src/read.rs
  - crates/domain/sw_reader/src/signal.rs
related: [PLAT-2]
---

- Done: the Timeline widget draws the tracks of the session's store, following session time while it records
  (`sw_timeline_ui`): a lane per recorded stream and the lanes of the acts. The Timeline page always holds it
  (PLAT-2); while there is no track it says how tracks get there and offers the ways to start.
- Done: a device's streams are found by walking its introspected API, each with its path and why it cannot be
  recorded, if so (`sw_devices/src/streams.rs`).
- Done: `capture.record` opens the streams asked for, or every one that can be recorded, and writes each on a track
  of its own at the time its items arrive (`sw_commands/src/record/mod.rs`, `sw_capture/src/record/mod.rs`). A sample stream
  is recorded as points too: a device's API does not state its period.
- Done: an item its device stamped (`ww_si::Timed`) stands at the device's time, where the device serves the
  standard `Clock`; every other item stands at its arrival (`sw_clock`, `sw_capture/src/stamp.rs`).
- Done: `capture` reads the tracks of the session's tapes and the lanes of their acts: the list, a summary, pages of
  items with a filter, one item, the item in effect at a time, a measurement and the growth of a recording
  (`sw_commands/src/read/`, on `sw_reader/src/read.rs`, `value.rs`, `signal.rs`).
