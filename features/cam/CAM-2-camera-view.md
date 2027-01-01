---
id: CAM-2
title: Camera view
status: wip
summary: The frame at the playhead with its number and time, and buttons and keys that go frame by frame.
code:
  - crates/ui/sw_camera_ui/src
  - crates/domain/sw_camera/src/picture.rs
tests:
  - crates/ui/sw_camera_ui/tests/it
  - crates/product/scopewright/tests/it/camera.rs
related: [CAM-1, CAM-3, CAM-4]
agents:
  area: views
  can: Open the Camera view on a camera's track.
  reach: [camera.open]
  words: [video, webcam]
---

The widget kind `camera`, opened on a camera's track by its lane's menu or by `camera.open`.

- Done: it follows the playhead, also while the timeline plays, and tells the number and the time of the frame.
- Done: "Frame back", "Frame forward" and "Start of frame", and the keys `,` and `.`. A button that cannot be used says why.
- Done: the buttons keep their place from a frame to a gap and back, so repeated clicks hit them.
- Done: "No frame here" where the camera has none, so the last frame before a gap never passes for one in it.
- Done: the place of the picture. A decoder hands pictures in through the trait `Pictures`; until one does, the view says
  that this version decodes none.
- Open: the decoder itself, over eventfull's frame source, once that decodes a packet track without FFmpeg.
- Open: zoom and pan. The newest frame while recording. The delay of the camera, which the view says is not measured.
