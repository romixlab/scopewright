# sw_reader

Reads a capture's tracks: items in time order, their values as fields and text, a series as a signal.

Layer `domain`, builds for wasm32. `TrackReader` reads the items of an events track of a run in time order, the late
ones merged in; `Grown` says how far a growing track got. `ItemDecoder` turns an item's payload into an `ItemValue`
by the API of the source that wrote it: its fields, a line of text and a number with its unit. `Signal` measures a
series track over a range: mean, extremes, RMS and integral.

`sw_capture` writes the tracks; this crate only reads them, for the `read` commands of `sw_commands`.
