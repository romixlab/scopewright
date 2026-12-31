# sw_capture

A capture: the eventfull run, its tracks, and the writers that turn device streams and observed properties into
items.

- `Captures`: the session's eventfull store in memory, on the host clock.
- `Capture`: one run being written, to which tracks are added at any time.
- `DeviceSource`: a stream of a device, whose track takes its key and layout from the device's API.
- `delay`: how far each source written is behind what is drawn of it, from samples of its items (REC-26).
- `Recorder`: one future that writes the items of every stream of a recording until it is dropped.

Layer `domain`. `sw_reader` reads the tracks written here; `sw_jobs` runs the analyses that write a result run.
