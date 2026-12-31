# sw_inspector_ui

The inspector of the selection, driven by the shared view, and the value of every track at the playhead.

Layer `ui`. `Inspector` draws the right panel of a window. What a widget gives the panel to show goes through
`sw_panels::inspected`, so no crate of this layer names another for it. While nothing is picked, and on a tab beside the
details, it lists every track of the project with what it says at the playhead (TL-382):

- `rows.rs`: the rows, in the order and the groups of the timeline's lanes, and the filter
- `reads.rs`: the reads of the tracks and of their values through the command API, one at a time, for the rows in sight
- `words.rs`: the value with its digits in place, its age, why there is none, the difference to the second mark
- `list.rs`, `look.rs`: the list and how a row of it looks
- `copying.rs`: the list as text or as a table
