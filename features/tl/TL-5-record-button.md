---
id: TL-5
title: Record button
status: done
summary: Start and stop a recording from the window, its inputs picked in the Record panel.
tests:
  - crates/product/scopewright/tests/it/transport.rs
related: [TL-286, REC-1, REC-20]
agents:
  area: record
  can: Record chosen sources of devices and sound cards, each started and stopped on its own.
  reach: [capture.record, capture.stop, capture.state]
  words: [start, stop, live]
---

- The bottom bar's record button opens and closes the Record panel on every page (TL-286, REC-20).
- The panel's Record sends `capture.record` with the ticked inputs, Stop sends `capture.stop` (REC-1).
- While a tape records, the tab shows its length, also for a recording an agent started.
