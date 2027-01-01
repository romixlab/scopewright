---
id: FILE-32
title: Robot view
status: wip
summary: A robot in the pose of the playhead, its joints bound to tracks in a list, and the import of a robot or a mesh.
code:
  - crates/ui/sw_poses_ui/src
  - crates/domain/sw_poses/src/import.rs
  - crates/product/scopewright/src/models.rs
tests:
  - crates/ui/sw_poses_ui/tests/it
  - crates/product/scopewright/tests/it/robot.rs
related: [FILE-31, FILE-33, FILE-30, FILE-29, FILE-34, FILE-35, FILE-36, TL-383]
agents:
  area: robots
  can: Show a robot of the project in a tile in the pose of the playhead, with its joints.
  reach: [layouts.open_widget#robot, window]
  lacks: "The import window is the person's: put the files in with data.put_file, then call poses.make."
  words: [URDF, MJCF, SDF, STL, 3D, arm, mesh]
---

The widget kind `robot`, opened on a pose set of the project, `files/poses/NAME.kdl`.

- Done: the robot follows the playhead, also while the timeline plays. The last pose stays until the next one is read, and
  the view says "loading" after a tenth of a second. The window never waits for a read.
- Done: what hangs on a joint without a value is grey, and its joints are named with the reason. A joint beyond its limits is
  drawn with its value as it is, marked, and told with how far. The foot names the oldest value and the largest clock error.
- Done: the list of the joints beside the robot, which folds away: value, track, age and limits. A joint, its part and its lane
  light up together.
- Done: a joint is bound by a click on a track in its list, or by a field dragged onto its row (TL-383). Then the unit, the
  ratio, the direction and the zero. Each change is a command of `poses` and one undo.
- Done: orbit, pan, zoom, fit, seven standard views, axes, and a ground whose squares are told in millimetres or metres. Z is up.
  A 3D mouse pans and zooms, as on charts.
- Done: a mesh of over 100,000 triangles, and those past 1,000,000 of a robot, are drawn coarse, and the view says so.
- Done: File, Import, Robot or mesh… and a drop on the window. The window tells the parts, the joints, the triangles, the size
  and what is left out. It asks the unit and the up axis of a mesh whose file does not say them. The files are copied into
  `files/models/NAME/`; the folder they come from is only read.
- Done: a robot file with the meshes it names is one import. A mesh dropped together with its robot file comes with it.
- Open: an import is one step of undo for each file, and not one for all.
- Open: a dropped folder. An `.xml` file of MuJoCo is imported from the menu alone, as other files end so too.
- Open: the web build takes in a mesh and a robot that names no other file; a page gets only the file that was picked.
- Open: a form for the track that turns the base; `poses.bind_base` sets it.
