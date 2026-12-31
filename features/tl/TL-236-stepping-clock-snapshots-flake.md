---
id: TL-236
title: Stepping-clock snapshots flake under load
status: done
summary: Run together with all UI crates, three timeline snapshot tests sometimes draw the act one clock step late; alone they pass.
tests:
  - crates/ui/sw_timeline_ui/tests/it/main.rs
agents:
  inside: tests that failed under load
---

Run with all the UI crates at once, `who_track`, `i2c_track` and `commentary_lane` of `sw_timeline_ui` sometimes draw
the act one clock step (750 ms) late; alone they pass. Their clock moves on every read; likely another thread reads it
during the act.

- Done: confirmed the cause, a race rather than a wall-clock read: the test's `SteppingClock` advanced on every
  `.now()` regardless of caller, so a background job of the session's own `Threads` (a store-change reader, such
  as a forecast) reading the clock mid-act stole a step meant for the act, shifting every read after it. The
  clock now only advances for the thread its `drive` named, until the next `hold`; every other reader sees it as
  it stands (`sw_timeline_ui/tests/it/main.rs`).
