---
id: SCR-15
title: Scripts that wait for an item
status: wip
summary: An item that matches a condition while recording gets a mark or a notice, stops the recording, or starts a script.
code:
  - crates/contracts/sw_items/src/script_entry.rs
  - crates/contracts/sw_script_api/src/entries.rs
  - crates/domain/sw_lane_filter/src/watch.rs
  - crates/domain/sw_script_track/src/on_item.rs
  - crates/domain/sw_script_track/src/arming.rs
  - crates/domain/sw_script_track/src/agreed.rs
  - crates/domain/sw_script/examples/entry_item_mark.rhai
  - crates/domain/sw_script/examples/entry_item_tell.rhai
  - crates/domain/sw_script/examples/entry_item_stop.rhai
  - crates/ui/sw_script_track_ui/src/on_item.rs
  - crates/ui/sw_script_track_ui/src/on_item/form.rs
  - crates/ui/sw_filter_ui/src/under.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/entries_on_item.rs
  - crates/domain/sw_script_rhai/tests/it/entry_examples.rs
  - crates/product/scopewright/tests/it/script_on_item.rs
related: [SCR-13, TL-380, REC-27]
agents:
  area: scripts
  can: Have a script wait for an item of a recording that matches a filter, then mark, tell or stop.
  reach: [scripts.entries.put, scripts.entries.change, scripts.entries.list]
  lacks: It is armed by a recording and starts none. Only the person agrees to what a recording of theirs starts.
  words: [trigger, alarm, first error, watch, condition]
---

"When an item matches…" in a lane's menu opens a form: the track, a condition, what is done and how often. It needs no script
written: a mark, a notice and a stop of the recording come with the app. Any program of the project can be chosen too.

- The entry is one of the script track (SCR-13) that runs `OnItem`. Its settings name the track and the filter, such as
  `{"track": 7, "filter": "id == 0x80", "per_minute": 10}`. The filter is the one a lane takes (TL-380), on the same engine.
- A recording arms it. Each item that matches starts the script with the item's time as its place, which
  `scripts.entries.here` tells. The script runs to its end, also when the recording ended before.
- It acts at the first match of each recording, or at each match up to a number a minute, counted by the time of the items. What
  was left out is counted, and the card over the flag shows it.
- It reads what was recorded, off the threads that record and draw. It shows how far it lies behind, and counts the items that went
  from memory before it looked at them. After the recording ended it judges the rest.
- The sign on the lane's head says "off", "your yes?", "armed", "fired 3×" or "failed". A click opens the menu with the switch.
- A recording by the person starts only what the person agreed to on this PC: the script, the track, the condition and the
  limit. A project that is opened arms nothing. A recording by an agent runs it with the agent's rights, and each command asks
  as if the agent called it.
- What the script does stands under its own name, and its run names who began the recording. It gets that one's rights and never
  more. When that caller left or was stopped, a match starts nothing and the entry says why, also when a new caller got its
  connection.

Missing: an item cannot start a recording, because only a recording arms the entry. That needs a watch on a source that is not
recorded.
