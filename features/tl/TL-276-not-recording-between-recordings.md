---
id: TL-276
title: Not recording between recordings
status: done
summary: "Every lane marks the time its source did not record with a quiet hatched band, named \"not recording\" where it fits."
code:
  - crates/ui/sw_timeline_ui/src/lib.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/not_recording.rs
---

Every lane marks the time its source did not record with a quiet hatched band, named "not recording" where it fits:
before its first recording, between two, and after a stopped last one up to now (eventfull's TL-277). The playhead and
the live edge stay as they were.

- Done: the panel gives the timeline the session's now while it is not empty (`TimelinePanel::follow` in
  `sw_timeline_ui/src/lib.rs`); `TimelinePanel::not_recording` reads a lane's marks.
- Tests: `sw_timeline_ui/tests/it/not_recording.rs`; the snapshots `three_days_folded`, `rate_of_uart`,
  `table_of_uart`, `histogram_of_uart`.
