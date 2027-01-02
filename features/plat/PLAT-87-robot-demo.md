---
id: PLAT-87
title: Robot demo
status: done
summary: The empty timeline's *Try the robot demo* opens a made robot arm at the moment an encoder loses a step, in lanes and model.
code:
  - crates/domain/sw_demo/src/arm.rs
  - crates/domain/sw_demo/src/imu.rs
  - crates/commands/sw_demo_commands/src/arm.rs
  - crates/ui/sw_timeline_ui/src/hints.rs
  - crates/ui/sw_poses_ui/src/widget.rs
  - crates/product/scopewright/src/window/desks.rs
  - crates/product/sw_web/src/address.rs
tests:
  - crates/domain/sw_demo/src/arm.rs
  - crates/tests/sw_commands_tests/tests/it/demo_arm.rs
  - crates/product/scopewright/tests/it/demo_arm.rs
related: [TL-384, TL-385, PLAT-60, PLAT-6, FILE-31, FILE-32, FILE-35]
agents:
  inside: the robot arm among the demos that PLAT-60 tells
---

- Done: `session.demo` with `RobotArm` makes an untitled project named Demo with one tape, `arm`: 8 s of three joints at
  100 samples a second. Each joint is a track of two channels, measured and setpoint, which its lane draws one over the
  other. From 5 s on the encoder of the elbow measures 15 degrees too little.
- Done: the project holds the arm, `files/models/arm/arm.urdf`, and its pose set, `files/poses/arm.kdl`. Both are written
  for the demo and are the app's own entries, so an undo leaves them.
- Written, not yet compiled or run: the track `imu`, an orientation sensor on the arm's hand that tumbles, 25 samples a second
  as a quaternion. Its samples from 3.0 s to 3.4 s are lost. The project says what its numbers mean, so its lane draws small
  turned models, and *Show large* opens the Orientation view beside the timeline.
- Done: the playhead opens on the first sample past the lost step, and the Robot view stands beside the timeline with the
  setpoints as the ghost. A drag over the timeline moves both robots; before that sample they are one.
- Done: the web page opens it by `?demo=arm`. The recording and both files take less than 32 kB, computed as it opens.
- No pretend dongle and no scripts come with it.
