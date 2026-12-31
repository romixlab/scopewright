---
id: TL-382
title: Every value at the playhead
status: wip
summary: What every track says at one time, in one read for agents and scripts, and as a list in the Inspector.
code:
  - crates/contracts/sw_capture_api/src/values.rs
  - crates/domain/sw_track_reads/src/values.rs
  - crates/domain/sw_reader/src/pace.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/made/values.rs
  - crates/tests/sw_commands_tests/tests/it/observed.rs
---

- `capture.values_at` tells what the tracks named say at a time, or every track of the project, at most 100 a page.
  `next` is the cursor of the next page. A track that is gone is named in `gone`; one that does not read says so.
- A value is told as its lane shows it at the playhead: the last item at or before the time, with its line, its number
  and unit where it is one number, and since when it holds.
- `due` is when the next item is due: a period on for samples. The pace of a device's stream whose samples come at times
  of their own is the longest of its last 8 steps. Events, states and a number told when it changes have no pace.
- Where there is no value, the answer says why: before the first item, in a gap (samples missing, updates missed, the
  link down), after the recording ended, no item at all.
- The tracks of a run are listed once and its relations read once, however many of them are asked for.
