# sw_camera_take

A camera's frames recorded onto a run as the camera sent them (CAM-4).

- `CameraTake`: one run. Its tracks are the packets, a frame each, their keys, the mark of each frame (the driver's time and
  number, the arrival, the flags) and what happened to the stream. Only the packets are a lane.
- `Shift`: where the clock of the frames' times stands on the time of day, and how exactly that is known.

A jump in the numbers of the frames is a gap on the packets, with the count of frames lost. Nothing is decoded, scaled or
encoded: raw pictures are refused.

Layer `domain`. `sw_camera_in` opens the cameras and runs the takes.
