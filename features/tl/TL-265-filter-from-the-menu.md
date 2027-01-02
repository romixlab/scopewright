---
id: TL-265
title: Filter from the menu
status: done
summary: Analyse ▸ Filter in a lane's menu asks for a field of the events and its range, then starts the filter track.
code:
  - crates/ui/sw_timeline_ui/src/lane_filters
  - crates/domain/sw_lane_filter/src/fields.rs
  - crates/commands/sw_commands/src/app_reads.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/filter_track.rs
  - crates/domain/sw_script_rhai/tests/it/lane_filters.rs
related: [TL-263, TL-380]
agents:
  inside: a lane's menu asks for what session.analyses.start takes as a filter
---

- Analyse ▸ Filter in an events lane's menu opens a line under the lane's head, the one of the lane filter (TL-380). It takes
  one field with a lower bound, an upper bound or both, such as `id >= 0x100 && id <= 0x10F`, and a yes or no as `cut == true`.
- The line offers the fields that `capture.fields` lists. Numbers are compared in the unit without a prefix.
- Enter starts the filter track (TL-263) with `session.analyses.start`, as "Keep only matches as a new track" does. The lane
  itself stays as it is. Esc closes the line and starts nothing.
- A text that is no range of one field says why, and Enter starts nothing.
- A lane whose events have no number shows the entry disabled with the reason. The menu alone knows it:
  `session.analyses.offers` lists the entry as on, and `capture.fields` tells what there is.
