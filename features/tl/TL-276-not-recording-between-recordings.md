---
id: TL-276
title: Not recording between recordings
status: done
summary: "Every lane marks the time its source did not record with a quiet hatched band, named \"not recording\" where it fits."
code:
  - crates/ui/sw_timeline_ui/src/drawn.rs
  - crates/ui/sw_timeline_ui/src/lib.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/not_recording.rs
---

Every lane marks the time its source did not record with a quiet hatched band, named "not recording" where it fits:
before its first recording, between two, and after it stopped while another source records on (eventfull's TL-277).
Once nothing records, no band grows: each ends where the session's last recording ended. The playhead and the live edge
stay as they were.

- Done: the panel gives the timeline the time up to which lanes are marked: now while the session records, else the end
  of its last recording (`Now::marks_to` in `sw_timeline_ui/src/drawn.rs`). While it records, the panel redraws
  without input, also in a view that let go of the live edge (`src/lib.rs`). `TimelinePanel::not_recording` reads a
  lane's marks.
- Tests: `sw_timeline_ui/tests/it/not_recording.rs`; the snapshots `three_days_folded`, `rate_of_uart`,
  `table_of_uart`, `histogram_of_uart`, `sound_card_second_take`.
