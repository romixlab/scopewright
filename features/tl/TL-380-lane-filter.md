---
id: TL-380
title: Filter of a lane
status: wip
summary: A filter typed in a lane's menu shows what matches as it is and dims the rest, with the matches counted on the head.
code:
  - crates/foundation/sw_filter/src
  - crates/domain/sw_script_rhai/src/walk/filter.rs
  - crates/domain/sw_script_rhai/src/walk/filter/leaf.rs
  - crates/domain/sw_lane_filter/src
  - crates/commands/sw_commands/src/session/lane_filters.rs
  - crates/contracts/sw_session_api/src/lane_filters.rs
  - crates/ui/sw_filter_ui/src
  - crates/ui/sw_timeline_ui/src/lane_filters
tests:
  - crates/foundation/sw_filter/tests/it/main.rs
  - crates/domain/sw_script_rhai/tests/it/filters.rs
  - crates/domain/sw_script_rhai/tests/it/lane_filters.rs
  - crates/tests/sw_commands_tests/tests/it/lane_filters.rs
  - crates/ui/sw_timeline_ui/tests/it/lane_filters.rs
related: [TL-263, TL-265, NET-5, NET-6, CAN-6]
agents:
  area: read
  can: Dim what does not match a filter in a lane, count the matches and step between them.
  reach: [session.lane_filters]
  words: [highlight, search, condition, expression]
---

- "Filter..." in a lane's menu opens a line under the head. The lane follows the text once it rests. A text that is no filter
  says where it is wrong, and the last good one stays. An emptied line takes the filter off with Enter.
- A filter is one expression of the scripts' language over the fields of an item: `id == 0x123 && EngineSpeed > 3000`,
  `port in [80, 443]`, `port in 8000..=8010`, `!extended`. The line offers the names the track has: those of the dissectors for
  packets, the identifier, the data and the signals of the DBC file for CAN, the described fields for every other track.
- Packets also take the filters of the Packets panel (NET-5), which are tried first. A text valid in both means the same.
- A comparison of one field is a check of `sw_filter`; one walk over an item answers all of them. Any other part, such as
  `EngineSpeed * 2 > limit` or `data[0] == 1`, runs as bytecode, only for the items the checks do not settle. It has a limit of
  steps and reads only the fields. The head then says that the filter is a slower one.
- A field that an item lacks passes no comparison, not even an unequal one.
- The head counts the matches, with "so far" while items are still judged. A click edits the filter, the cross takes it off.
- The menu goes to the next and the previous match, and so do Alt+] and Alt+[. An entry without a match to go to says why. "Keep only matches as a new track" makes a lane of packets (NET-7) or a
  filter track (TL-263) where one of them takes the filter, and is off with the reason elsewhere.
- Each filter is judged on a thread of its own, what the window shows first, in pieces of 4,096 items. It follows a recording and
  a DBC file that is put in anew. Items that may still move, as one comes out of order, are judged at once; those that moved are
  judged again. The text is kept with the project; the result is never saved.
- While a person types, the lane shows each text that rested, and `session.lane_filters.list` tells it. The project keeps the last
  one once the line loses the keyboard or closes, so all the typing is one undo step.
- `session.lane_filters` lists, sets and clears the filters, and tells what fields a track offers.
- `sw_benchmarks filters` times a million CAN frames and a million packets.

Items that came late are kept apart from the lane (their backfill run): it does not draw them, so the filter does not count them.

Open: a series of samples takes no filter yet, and its menu entry says so. It will take a condition on its numbers. The web build has
no lane menus and draws no filters.
