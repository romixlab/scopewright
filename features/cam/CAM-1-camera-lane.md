---
id: CAM-1
title: Camera lane
status: wip
summary: A track of compressed video packets is a camera; its frames, key frames and gaps show, and commands go frame by frame.
code:
  - crates/contracts/sw_camera_api/src
  - crates/domain/sw_camera/src
  - crates/commands/sw_commands/src/camera.rs
  - crates/domain/sw_jobs/src/camera.rs
  - crates/ui/sw_timeline_ui/src/lane_entries.rs
tests:
  - crates/domain/sw_camera/src/frames.rs
  - crates/tests/sw_commands_tests/tests/it/camera.rs
  - crates/product/scopewright/tests/it/camera.rs
related: [CAM-2, CAM-3, CAM-4, NET-6, AI-33]
agents:
  area: read
  can: Tell which frame of a recorded camera is at a time, and go from frame to frame over gaps.
  reach: [camera.frame, camera.step, camera.jump]
  lacks: What the frames show is not decoded yet.
  words: [video, webcam, frame, picture]
---

A camera is a track of video packets, one packet a frame, as eventfull stores them. Nothing is decoded to draw its lane.

- Done: the lane tells key frames from the others by colour and leaves a gap empty. The Inspector and the tooltip tell the
  kind of frame, its size, its group and the size of its picture.
- Done: `camera.frame` tells the frame at a time or at the playhead, with its number, start and end, and the frames beside it.
  Where the next frame is two frame times away or more, no frame is told: that is a gap.
- Done: `camera.step` moves the playhead a frame on or back, from a gap to the frame at that end. `camera.jump` moves it to
  the start of the frame it stands in.
- Done: "Camera view..." in the menu of the lane sends `camera.view`, which opens the Camera view (CAM-2).
- Open: small pictures on the lane, which need a decoder.
