---
id: TL-382
title: Every value at the playhead
status: done
summary: What every track says at one time, in one read for agents and scripts, and as a list in the Inspector.
code:
  - crates/contracts/sw_capture_api/src/values.rs
  - crates/domain/sw_track_reads/src/values.rs
  - crates/domain/sw_reader/src/pace.rs
  - crates/ui/sw_inspector_ui/src/list.rs
  - crates/ui/sw_inspector_ui/src/rows.rs
  - crates/ui/sw_inspector_ui/src/words.rs
  - crates/ui/sw_timeline_ui/src/lane_list.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/made/values.rs
  - crates/tests/sw_commands_tests/tests/it/observed.rs
  - crates/product/scopewright/tests/it/at_playhead.rs
agents:
  area: read
  can: Read what every track says at one time, in one call.
  reach: [capture.values_at]
  words: [playhead, state, value]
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

The list "At the playhead" in the Inspector (PLAT-2): alone while nothing is picked, else on a tab beside the details.

- Every track of the project is one row, in the order and the groups of the active timeline's lanes; a lane of one run has a
  row of its own. Hidden and folded lanes are listed too, and tracks without a lane come last. While no timeline is on
  screen, tracks are grouped by the file or device they come from.
- A number keeps five digits of the largest value its row showed, in one prefix with room for the sign, so nothing moves
  while it plays. A state shows its name and since when it holds.
- The age ("12 ms ago") shows once the next sample is due. A value older than its track's pace says "late" as well. While
  the playhead goes with a recording, a value is late 500 ms after it was due, as samples of a device come in blocks.
- Before the first value, in a gap and after the end a dash shows, with the reason below it.
- The start of the selection is the second mark: each row then shows the difference since it, or "same" or "changed" for
  values that are not two numbers of one unit.
- The filter takes words of the name and the group; "Only shown lanes" leaves out what is hidden, folded or without a lane.
- "Copy text" and "Copy table" read and copy all rows of the list, also those out of sight. The table has tabs between its
  cells and all digits; a text that a spreadsheet takes for a formula gets a `'` before it.
- A click selects the track, keeps the selected range and brings its lane in sight. A row and its lane light up together.
- A row is dragged onto a lane or an axis, and one of a track with several fields folds them out (TL-383).
- Only the rows in sight and a few around them are read, off the frame, one read at a time and at most ten a second.
