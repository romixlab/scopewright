---
id: FILE-35
title: Setpoint and second recording as a ghost
status: done
summary: A robot shows see-through beside its setpoints or another recording, and a button goes to the largest error.
code:
  - crates/contracts/sw_poses_api/src/ghost.rs
  - crates/contracts/sw_poses_api/src/setpoint.rs
  - crates/domain/sw_poses/src/ghost.rs
  - crates/domain/sw_poses/src/worst.rs
  - crates/domain/sw_track_reads/src/runs.rs
  - crates/domain/sw_track_reads/src/steps.rs
  - crates/ui/sw_poses_ui/src/ghosts.rs
  - crates/ui/sw_poses_ui/src/legend.rs
  - crates/ui/sw_poses_ui/src/setpoint.rs
  - crates/ui/sw_poses_ui/src/worst.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/pose_ghosts.rs
  - crates/domain/sw_poses/src/worst.rs
  - crates/domain/sw_poses/tests/it/text.rs
  - crates/ui/sw_poses_ui/tests/it/ghosts.rs
related: [FILE-31, FILE-32, FILE-34]
agents:
  area: robots
  can: Compare a robot with its setpoints or with another recording, and find the moment of the largest error.
  reach: [poses.bind_setpoint, poses.unbind_setpoint, poses.runs, poses.ghost, poses.worst]
  lacks: One search reads at most 2,000,000 samples; give a range or fewer joints for a longer recording.
  words: [robot, setpoint, target, following error, tracking error, ghost, deviation, compare]
---

A bound joint can name a second track, its setpoint. It stands in the text of the pose set:

```kdl
pose-set model="files/models/crane/crane.urdf" {
    joint "shoulder" track="arm/angle" unit=deg
    ghost setpoint {
        joint "shoulder" track="arm/angle_told" unit=rev
    }
}
```

- Done: without a unit, a ratio, a sign or a zero of its own, a setpoint counts as the measured number does.
- Done: the Robot view draws the setpoints as a second robot, see-through and in one colour. Only the parts that stand elsewhere
  are drawn, and a click does not pick them.
- Done: in place of the setpoints another recording of the same tracks, at the same time after its start. The recording the
  playhead is in is the measured one.
- Done: a legend names both robots, the joints without a setpoint and those without a value, with the reason.
- Done: "Worst joint" tells the joint furthest off at the playhead, one that turns and one that slides. A joint that turns
  without an end is at most half a turn off.
- Done: "Largest angle error" and "Largest length error" put the playhead to the first moment of the largest error. They search
  the marked range, else what the timeline shows, and only the selected joints where some are selected.
- Done: the search runs off the window's thread, reads at most 2,000,000 samples and says when that is not enough. "Stop" ends it.
- Done: a joint's setpoint is chosen in its form or dragged there from the timeline. Its lane lights up with the joint.
- A layout keeps whether the setpoints show. The other recording is chosen anew after a start.
