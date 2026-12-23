# sw_reader

Reads a capture's tracks: items in time order, their values as fields and text, a series as a signal.

Layer `domain`, builds for wasm32. `TrackSource` is a run as it is written now or as the project keeps it.
`TrackReader` reads the items of one track in time order: events with the late ones merged in, or the samples of a
series. `Grown` says how far a growing track got. `ItemDecoder` turns an item into an `ItemValue` by the definition of
its track and the API of its device. That value has fields, a line of text and a number with its unit. `Signal` measures a
series track over a range: mean, extremes, RMS and integral.

`sw_capture` writes the tracks; this crate only reads them, for the `read` commands of `sw_commands`.
