# sw_device_capture

The streams of devices as tracks: what a device stream is on a track, and the recorder that writes its items.

- `DeviceSource`: a stream or an observed property of a device, whose track takes its key and layout from the device's API.
- `DeviceOrigin`: which device it was recorded from, kept beside its track (TL-274).
- `Recorder`: one future that writes the items of every stream of a recording until it is dropped. An item stands at the
  time its device took it, where the device tells it, else at its arrival.
- `Extent`: where an item ends, for a stream whose API does not tell.

Layer `domain`. `sw_capture` holds the run and adds the track of a source to it; `sw_session` starts the recorder.
