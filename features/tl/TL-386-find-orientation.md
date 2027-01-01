---
id: TL-386
title: Find the orientation from the data
status: wip
summary: The accelerometer and gyroscope of a device rank what its orientation numbers mean; three motions say how the sensor sits.
related: [TL-384, TL-385, AI-1]
code:
  - crates/contracts/sw_session_api/src/orientations.rs
  - crates/domain/sw_turns/src
  - crates/domain/sw_track_reads/src/extents.rs
  - crates/domain/sw_track_reads/src/numbers.rs
  - crates/domain/sw_commands/src/session/orientations.rs
  - crates/domain/sw_commands/src/turns.rs
  - crates/ui/sw_orient_ui/src
  - crates/ui/sw_timeline_ui/src/find_asked.rs
  - crates/ui/sw_timeline_ui/src/large.rs
tests:
  - crates/domain/sw_turns/src
  - crates/tests/sw_commands_tests/tests/it/orientations.rs
  - crates/ui/sw_orient_ui/tests/it/finds.rs
  - crates/ui/sw_timeline_ui/tests/it/orientation.rs
agents:
  area: analyse
  can: Find from a recorded accelerometer and gyroscope what the numbers of a track mean, and how its sensor is mounted.
  reach: [session.orientations.find, session.orientations.find_mounting]
  lacks: Only the Z axis is looked for as up, and nothing is set by itself.
  words: [IMU, quaternion order, Euler order, accelerometer, calibrate, mounting, north east down, aircraft]
---

Written, not yet compiled or run.

- "Find orientation from the data…" in a lane's menu opens the large view with the answers; the view has the button too. It is
  offered for a track of 4, 3 or 9 numbers, and for one that says an orientation already.
- It compares the order of the numbers, body to world or back, Z up or Z down, and degrees, radians or turns where the samples tell
  no unit. Each answer has its error in degrees: of its up against the accelerometer at rest, and of its turns against the gyroscope.
- The sensors are on the track itself or on another track of the same device in the same recording. An agent can name them.
- "Cannot decide" comes with the reason and the motion to record: no accelerometer, too few moments, never tilted, none fits, or
  several fit alike. The limits are constants of `sw_turns`: 40 moments at rest, a tilt of 15° in 10 of them, an error of at most
  10°, and a lead of 3° over the next answer.
- The person picks an answer, and only then it is kept, by `session.orientations.set`. One undo takes it back.
- Three motions say how the sensor sits: held level, tilted forward, turned left. At each the person clicks its button, live or at
  the playhead. The view offers the nearest mounting at right angles and the measured one. The lane draws by it too.

Missing:

- An accelerometer that tells gravity itself, down at rest, has Z up and Z down change places. Nothing in the data tells the two apart.
- The group Orientation in a lane's menu is eventfull's and takes no entry of the app, so the entry stands beside it. A call for
  entries of the host in that group is missing in `eventfull_timeline`. The group marks no row for a mounting off right angles.
