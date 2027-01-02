---
id: FILE-31
title: Joints bound to tracks
status: wip
summary: A pose set says which track moves which joint of a robot, and commands tell how the robot stands at any time.
code:
  - crates/contracts/sw_poses_api/src
  - crates/domain/sw_poses/src
  - crates/commands/sw_pose_commands/src/poses.rs
  - crates/domain/sw_track_reads/src/numbers.rs
  - crates/domain/sw_track_reads/src/clocks.rs
  - crates/domain/sw_track_reads/src/in_file.rs
tests:
  - crates/domain/sw_poses/tests/it
  - crates/domain/sw_poses/src/moment.rs
  - crates/tests/sw_commands_tests/tests/it/poses.rs
  - crates/tests/sw_commands_tests/tests/it/poses_files.rs
  - fuzz/fuzz_targets/pose_text.rs
related: [FILE-30, FILE-29, FILE-32, FILE-33, FILE-35, DATA-2]
agents:
  area: robots
  can: Bind the joints of a robot file to tracks and tell the pose of the robot at a time.
  reach: [poses.make, poses.robot, poses.bind, poses.bind_base, poses.pose, poses.part, poses.text, poses.write, poses.list, poses.get, poses.use_robot, poses.unbind, poses.remove]
  lacks: A number that turns a motor moves no sliding joint over a lead screw.
  words: [URDF, MJCF, arm, kinematics, 3D, encoder]
---

A pose set is a text in the project, `files/poses/NAME.kdl`. The robot file and its meshes lie in the project too, in one
folder; nothing outside of that folder is read.

```kdl
pose-set model="files/models/crane/crane.urdf" {
    base track="crane/imu.attitude" order=wxyz direction=body-to-world world=z-down {
        fields "q.w" "q.x" "q.y" "q.z"
    }
    joint "shoulder" track="crane/motor1.position" unit=rev ratio=9.0 sign=-1 zero=(deg)12.4
    joint "elbow" track="crane/motor2.state" field="msg.angle" unit=count counts-per-turn=4096
}
```

- Done: a joint names a track by the role of its device and its path there, then a field or a channel. Its value is
  sign x number x unit / ratio + zero. A sliding joint takes lengths, a turning one takes angles.
- Done: the unit of the track holds. A unit in the binding has to be of the same kind; without either there is no value.
- Done: a track of a file, such as a robot log in MCAP, has the name that `session.sources.list` gives it:
  `track="file/arm.shoulder[arm_log.mcap]" field="value"`. The short name of earlier versions is taken too, the file without its
  ending in place of a device: `track="arm_log/arm.shoulder"`. Another log needs another binding, and two files of one name
  count as one.
- Done: a number that carries its unit in each item is read by it. Radians, degrees, turns, metres and
  millimetres convert, and arrows and colours convert their rates too. `poses.bind` refuses a track of another dimension and says why.
- Done: the base takes a quaternion or three angles. The order, the direction and which way Z points have to be said.
- Done: `poses.pose` gives each joint its own last sample at or before the time, with its age. Where there is none it says
  why; that is never told as 0. A value beyond a limit stays as it is, and by how much it is beyond is told.
- Done: where two recordings of a track have a value at the same time, the one on top of the timeline counts.
- Done: tracks on several clocks are read through the clock maps. The largest known error is told, and how many values
  have an error nobody knows.
- Done: `poses.part` tells where a part of the robot is.
- Done: making, binding, changing and removing are one step of undo each.
- Done: `poses.text` and `poses.write` give and take the text. A text is at most 64 KiB, 128 joints and 32 levels deep; an
  error tells its line and column. A text put in stays as it is until a binding is changed, which writes it anew without
  its comments.
- Left: an angle of a motor that moves a sliding joint over a lead screw; matrices.
