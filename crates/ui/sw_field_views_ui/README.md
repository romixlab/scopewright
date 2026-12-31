# sw_field_views_ui

Fields of tracks in the views of the timeline: the lanes a track's parts split into, lanes of dragged fields, and the
paths of an XY view.

Layer `ui`, builds for wasm32. `sw_timeline_ui` draws with it and owns the timeline and the XY widget.

`Splits` holds the lanes that a track of structs, enums and arrays splits into, their menu and the note of what has no
lane. It also holds the lanes of fields that the project keeps, and offers all of them to a field that is dragged
(`sw_panels::field`). Each is a view lane of eventfull's timeline and reads its items as it paints.

`PairRead` reads the path of two channels, `FieldPath` one with a field on an axis, a step a frame. `on_axes` says what
the axes of a view show.

`sw_lane_split` says how a type splits and draws nothing. The drags are tested in `sw_timeline_ui`, on a whole timeline.
