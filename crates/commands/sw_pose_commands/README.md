# sw_pose_commands

Robots and orientations over the command API: the `poses` area and the `session.orientations` level.

Layer `commands`, builds for wasm32, no egui. `PosesArea` and `OrientationsLevel` serve over a `PoseHost`, the trait through
which they reach the app that serves them. `sw_commands` implements that trait and mounts both behind its gate.

- `poses`: the joints of a robot bound to tracks, and the pose at a time (FILE-31). The app's own windows read a robot with
  its functions, since no command carries the shapes of a robot.
- `orientations`: how the numbers of a track say an orientation, the model that turns by them, and what the data says they
  mean (TL-384, TL-385, TL-386).
- `host`: what both need of the app and its sessions.

The reckoning is in `sw_poses` and `sw_turns`. This crate finds the session, runs the work off the caller's thread and turns
errors into answers.
