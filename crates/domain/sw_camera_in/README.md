# sw_camera_in

The cameras of this PC as inputs of a recording (CAM-4).

- `Cameras`: lists the cameras without opening one, asks one for its sizes, previews and records it. An open camera has one
  stream and one thread, which the preview and the recording share. It closes once nobody wants it.
- `Leave`: what every way to an open camera asks for. The crate asks nobody: `sw_commands` makes a leave in one place, for a
  person, or for an agent or a script once the person said yes to that call.
- `Pc`: the cameras of a PC as a port. Linux has `eventfull_camera_v4l2`; the other systems and the web say why they have none.
  A test brings `eventfull_camera_in`'s fake.
- `Place`: where a recording goes. `sw_recording::outside` keeps it among the takes of its session.

An unplugged camera's recording goes on once the camera is back, on the same lane (REC-19). A camera stops alone when the disk
has less left than `data.keep_free`: the signals go on.

Limits: 64 MB of frames wait for the disk (`WAITING_MAX`), a frame has at most 32 MB (`FRAME_MAX`) and a side 8,192 pixels
(`SIDE_MAX`), all kept by `eventfull_camera_in`. What is past them is dropped or refused, and counted.

Layer `domain`.
