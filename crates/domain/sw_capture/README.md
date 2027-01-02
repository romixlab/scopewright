# sw_capture

A capture: the eventfull run, its tracks, and the writers of their items.

- `Captures`: the session's eventfull store in memory, on the host clock.
- `Capture`: one run being written, to which tracks are added at any time.

Layer `domain`. `sw_device_capture` tells the track of a device's stream and records its items. `sw_reader` reads the tracks written here; `sw_jobs` runs the analyses that write a result run.
