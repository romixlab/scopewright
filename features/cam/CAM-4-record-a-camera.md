---
id: CAM-4
title: Record a camera beside the signals
status: wip
summary: A camera of the PC is an input of the Record panel; its frames record untouched beside the signals, each with its time and number.
code:
  - crates/domain/sw_camera_in/src
  - crates/domain/sw_camera_take/src
  - crates/domain/sw_take/src
  - crates/domain/sw_session_clock/src/lib.rs
  - crates/domain/sw_recording/src/outside.rs
  - crates/domain/sw_commands/src/camera_leave.rs
  - crates/domain/sw_commands/src/camera_inputs.rs
  - crates/domain/sw_commands/src/camera_record.rs
  - crates/ui/sw_camera_in_ui/src
  - crates/ui/sw_panels/src/preview.rs
  - crates/product/sw_scene_ui/src/pictures/cameras.rs
tests:
  - crates/domain/sw_camera_in/tests/it
  - crates/domain/sw_camera_take/tests/it
  - crates/tests/sw_commands_tests/tests/it/camera_asks.rs
  - crates/tests/sw_commands_tests/tests/it/camera_records.rs
  - crates/ui/sw_camera_in_ui/tests/it
  - crates/product/scopewright/tests/it/camera_preview.rs
related: [CAM-1, CAM-2, CAM-3, REC-19, REC-21, AI-3]
agents:
  area: record
  can: Record a camera of the PC beside the signals, preview it, and choose its size, rate and exposure.
  reach: [camera.inputs, camera.ask_offers, camera.preview, camera.end_preview, camera.set_up, camera.close, capture.record]
  lacks: The person is asked each time you open a camera. Linux alone has cameras, and one that sends raw pictures alone is refused.
  words: [webcam, video, film, picture, USB camera]
---

Nothing opens a camera but a click of the person on Preview, Record or "Ask for its sizes". Preview is off at each start. While
a camera is open, the bottom bar shows its name and a button that closes it.

- An agent, a script and an agent on another PC ask the person each time, for its sizes, a preview and a recording alike. No
  rule, grant or earlier yes covers it. A reading of a level asks too and opens nothing, as a camera has none.
- A recording of everything does not take a camera: it records when it is named.
- The preview is blank on every picture, film and area an agent gets, with the reason `Camera`. It is of no project, so the leave
  of CAM-3 does not show it. It is blank in the pictures of a bug report too, also in one a person makes.
- The frames are kept as the camera sent them, JPEG or H.264. Beside them lie the driver's time, the arrival, the number and
  the flags of each. A jump in the numbers is a gap, with the count of the frames lost.
- A frame's time is when the driver got it. The light was seen up to about 100 ms earlier. No camera's delay is measured yet, and
  the panel and the recording say so.
- The panel shows the measured size an hour, "Too dark: 15 instead of 30 frames a second", the frames lost, which program has
  the camera, and what to do where the system allows none.
- Set up has the size, the rate, a fixed exposure and "Keep the frame rate". It counts from the next opening.
- An unplugged camera goes on by itself once it is back (REC-19).
- The list of cameras is read every 2 s while the panel shows, so a camera plugged in later appears.
- After a crash the recording is offered with its time, all but its last seconds (REC-24).
- At the space that the setting `data.keep_free` keeps, the camera stops and the signals go on.
- Open: cameras on Windows, macOS and the web, which say why they are off. Raw pictures. A preview of H.264. A measured delay.
