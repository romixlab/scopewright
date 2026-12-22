---
id: TL-5
title: Record button
status: done
summary: Start and stop a recording from the window, its sources picked from the Sources tree.
tests:
  - crates/ui/sw_session_ui/tests/it/record.rs
related: [TL-286]
---

- The bottom bar's record button opens and closes the Sources tool on every page (TL-286).
- The Sources tool lists each device by role with its sources as check boxes; one that cannot be recorded is
  disabled with the reason. Record sends `capture.record` with the sources ticked, Stop sends `capture.stop`
  (`sw_session_ui`: `tree.rs`, `record.rs`).
- While a tape records, the tab shows its length and marks the sources it writes, also for a recording an agent
  started. It follows `session.history.changes` (`model.rs`). Tests: `sw_session_ui/tests/it/record.rs`.
