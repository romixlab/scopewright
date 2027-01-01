---
id: TL-385
title: Orientation view
status: wip
summary: A large model turns as a track says, under the pointer, at the playhead or live, with its convention, its numbers and their age.
related: [TL-384, FILE-29, FILE-32, PLAT-87, AI-1]
code:
  - crates/contracts/sw_session_api/src/orientations.rs
  - crates/domain/sw_turns/src
  - crates/domain/sw_commands/src/session/orientations.rs
  - crates/domain/sw_commands/src/turns.rs
  - crates/domain/sw_data/src/track_settings.rs
  - crates/domain/sw_track_reads/src/numbers.rs
  - crates/ui/sw_models_ui/src
  - crates/ui/sw_orient_ui/src
  - crates/ui/sw_timeline_ui/src/large.rs
tests:
  - crates/ui/sw_orient_ui/tests/it
  - crates/tests/sw_commands_tests/tests/it/demo_arm.rs
  - crates/tests/sw_commands_tests/tests/it/orientations.rs
agents:
  area: views
  can: Tell what the numbers of a track mean as an orientation, show its model large, and choose a mesh file of the project as the model.
  reach: [session.orientations.get, session.orientations.set, session.orientations.clear, session.orientations.set_model, layouts.open_widget#orientation]
  lacks: Two tracks with one label share a model on their lanes; the large view draws each its own.
  words: [IMU, attitude, quaternion, Euler, rotation, gyroscope, 3D, pose]
---

Written, not yet compiled or run.

- *Show large* in the menu of a lane that says an orientation opens the view beside the timeline. An agent opens it by
  `layouts.open_widget` with the kind `orientation` on the `Track` source.
- The model stands as the track says under the pointer while that is over its lane, in the same frame. Else it stands as at
  the playhead, else as now while the track records. The view says which of the three it is.
- The convention always shows in words: "wxyz, body to world, Z up". Under it stand the numbers, the time and the age of the value.
  A value older than the pace of its track is marked.
- A value is held until the next one, as on the lane. In a gap, before the first sample and after the last one no model is
  drawn, and the view says why. Numbers that are only near a turn are drawn at length 1, and their length is told.
- The camera turns, moves and zooms by mouse, by the buttons of the sides and by a 3D mouse. The layout saves it.
- The model is a built-in body with a long nose, a fin and two colours, or a mesh file of the project. The choice is the
  project setting `orientation_model/<track>`, the track as 16 hex digits. The lane draws the same model.
- `session.orientations.set_model` chooses it. It refuses a file that is not in the project and one that is no mesh. The view
  calls the same command.

Missing:

- Two tracks with the same label share a model on their lanes. `GpuLanes::set_model` of eventfull takes the label of a track, with
  the name of the orientation after a dot, as its key. It needs the id of the track beside that name, and the drawn icon has
  to carry the id.
- No turn is computed between two samples.
- What the view adds to the size of the web page, and the time of a frame, is not measured.
