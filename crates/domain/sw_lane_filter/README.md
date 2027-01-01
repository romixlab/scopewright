# sw_lane_filter

The filters of lanes at work (TL-380): what matches is drawn as it is, the rest of the lane dimmed.

- `Fields`: what the items of a track offer a filter. Packets give the names of the dissectors, CAN frames their identifier
  and data and, with a DBC file, their signals, every other track the fields its describer names.
- `LaneFilters`: the filters of the open sessions. Each has a thread that judges the runs of its lane, the visible part
  first, a bounded piece at a time, and goes on with a recording.
- `TriedFilter`: a text a lane shows while a person types it. The project does not keep it, so typing makes no undo steps.
- `Watch`: the same filter asked of one track of a recording as it grows, for an entry that waits for an item (SCR-15). It
  tells each match once, and counts what was gone before it was judged.
- `open`: items whose numbers are not final are judged too. Where one comes out of order, those after it are judged again.
- `results`: the one module that uses the results of eventfull and `eventfull_filter::Judge`.

The text of a filter is kept with the project; a result never is. Layer `domain`.
