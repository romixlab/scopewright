---
id: FILE-36
title: Robot in pictures, films and a row on the timeline
status: wip
summary: Pictures and films show a robot in the pose of each frame's time; a lane shows it as a row of small pictures.
code:
  - crates/contracts/sw_picture_api/src
  - crates/domain/sw_pictures/src
  - crates/product/sw_scene_ui/src/offstage.rs
  - crates/ui/sw_export_ui/src/film
  - crates/ui/sw_poses_ui/src/export.rs
  - crates/ui/sw_poses_ui/src/portrait.rs
  - crates/ui/sw_poses_ui/src/row.rs
  - crates/ui/sw_poses_ui/src/row
  - crates/ui/sw_timeline_ui/src/given_lanes.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/robot_pictures.rs
  - crates/product/scopewright/tests/it/robot_pictures.rs
  - crates/ui/sw_poses_ui/tests/it/portrait.rs
  - crates/ui/sw_poses_ui/tests/it/row.rs
related: [FILE-32, AI-33, PLAT-83, CAM-3]
agents:
  area: views
  can: Take a picture of a robot at any recorded time, or draw a film of it, also with a lane below it.
  reach: [picture.take, picture.video.render]
  lacks: The row of small pictures on the timeline is switched on by the person, with the button "Row" of the Robot view.
  words: [robot, pose, film, video, picture, animation, arm]
---

- `picture.take` of a `Robot` draws a pose set of the caller's project at a time asked, off screen. Its text tells each joint
  with its value, or why it has none. No view has to show the robot, and none moves.
- `picture.video.render` of a `Robot` draws a span. Each frame waits for the pose of its own time and for the meshes, so none
  shows an older pose. A lane `beside` it stands below the robot with its playhead at the same time.
- The robot is seen from where a view of the pose set looked at it last; where none did, all of it from the corner above.
- A pose set of another project is refused and nothing is drawn. A camera's lane below the robot is blank for an agent until
  the person lets it see frames (CAM-3).
- "Export…" in the Robot view opens the export window with a picture, a video and the data of the joints. A video can have a
  lane below the robot.
- "Row" in the Robot view puts a lane on the timeline, in every window of the project: the robot in one small picture at as many
  moments as fit, the left edge of each at its time. A layout keeps whether it shows. The lane goes when the view closes.
- The small pictures are drawn on a thread of their own, and at most 256 of a robot are kept. A place says "no pose" where a
  joint has no value. The pointer on a picture tells its time and each joint.
- A change of the tracks reads each pose again; a change of the files, or of the colours, draws each picture again.
- Open: a film or a picture of lanes does not show the row.
