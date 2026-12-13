# sw_capture

A capture: the eventfull run, its tracks, and the writers that turn device streams and observed properties into
items.

- `Captures`: the session's eventfull store in memory, on the host clock.
- `Capture`: one run being written, to which tracks are added at any time.
- `DeviceSource`: a stream of a device, whose track takes its key and layout from the device's API.
- `Recorder`: one future that writes the items of every stream of a recording until it is dropped.
- `TrackReader`: the items of one track in order of start, those that came late among the others.
- `ItemDecoder`: an item as a value with its text, its fields and its number.
- `Signal`: the mean, extremes and integral of a track of numbers over a range.

Layer `domain`.
