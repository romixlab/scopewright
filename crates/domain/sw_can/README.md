# sw_can

CAN buses: frames on a track, send, periodic messages.

Layer `domain`, builds for wasm32, no egui. Written so far, the frames of a bus on the timeline (CAN-2):

- `FrameDescriber` tells a received frame (`ww_can_bus::RxFrame`) as its identifier and data in hex, classed data,
  remote or FD. Its fields `id`, `extended`, `length`, `data` and `kind` are what a filter, the event table and the
  histogram read.
- `wire::frame_bits` counts a classic frame's bits on the bus from its start of frame to its end of frame, stuff
  bits included, and `wire::frame_time` turns them into a time at a bit rate.

Sending and periodic messages are not written yet.
