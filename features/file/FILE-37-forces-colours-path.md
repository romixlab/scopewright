---
id: FILE-37
title: Forces, colours and a path on a robot
status: done
summary: A robot shows forces and torques as arrows, one quantity as the colour of its parts, and the path of a point.
code:
  - crates/contracts/sw_poses_api/src/shown.rs
  - crates/domain/sw_poses/src/arrows.rs
  - crates/domain/sw_poses/src/colours.rs
  - crates/domain/sw_poses/src/quantity.rs
  - crates/domain/sw_poses/src/shown.rs
  - crates/domain/sw_poses/src/span.rs
  - crates/domain/sw_poses/src/trace.rs
  - crates/ui/sw_poses_ui/src/guides.rs
  - crates/ui/sw_poses_ui/src/shown.rs
  - crates/ui/sw_poses_ui/src/shown
tests:
  - crates/tests/sw_commands_tests/tests/it/pose_shown.rs
  - crates/domain/sw_poses/tests/it/text.rs
  - crates/ui/sw_poses_ui/src/guides.rs
  - crates/ui/sw_poses_ui/tests/it/shown.rs
related: [FILE-31, FILE-32, FILE-34, FILE-35, FILE-36]
agents:
  area: robots
  can: Show forces and torques as arrows on a robot, one quantity as the colour of its parts, and the path of a point.
  reach: [poses.bind_arrow, poses.unbind_arrow, poses.scale_arrows, poses.bind_colour, poses.bind_trace, poses.arrows, poses.colours, poses.trace]
  lacks: A path goes back at most an hour and has at most 1,000 points.
  words: [robot, force, torque, arrow, temperature, colour, path, trajectory, gripper]
---

What is shown beside the pose stands in the text of the pose set, below the joints:

```kdl
pose-set model="files/models/crane/crane.urdf" {
    joint "shoulder" track="arm/angle" unit=deg
    arrow force part="hand" unit=N {
        x track="arm/fx"
        z track="arm/fz" sign=-1
    }
    arrow torque joint="elbow" unit=Nm {
        axis track="arm/torque"
    }
    arrow-scale force=(mm)10 torque=(mm)50
    colour "temperature" low=20 high=80 unit="°C" {
        part "upper" track="arm/warm"
    }
    trace part="hand" span=(s)5
}
```

- Done: a force of one to three tracks is an arrow at a joint or a part, along the axes of the part or of the world.
- Done: a torque is a turned arrow about the axis of its joint. Its radius is its size, below 0 it turns clockwise.
- Done: the value stands at the arrow. One too short to see is a dot with its value, one longer than the ground is cut and says so.
- Done: a legend tells how long one round number is drawn. A person sets the length of 1 N and the radius of 1 Nm.
- Done: one quantity colours the parts on a scale of the charts' palette, with both ends as numbers. The value is text on hover, in
  the list of the joints and in the form.
- Done: a part whose value is missing is grey and says why. A missing arrow is named with the reason, never drawn as 0. A value
  older than a second says its age.
- Done: the path of a point over a span before the playhead, 5 s at first, as seen from the root part. It has a bounded number of
  points and breaks where a joint has no value.
- Done: a number dragged from the timeline onto a part moves its joint, is a force or a torque there, or colours it, by its unit. One
  without a unit asks what it is.
- Done: pictures and films of the robot show the same. The row of small pictures shows the arrows and colours without words.
