---
id: FILE-30
title: Robot files
status: wip
summary: A robot is read from its file as a tree of parts and joints, and every part is placed from the values of the joints.
code:
  - crates/foundation/sw_robot
tests:
  - crates/foundation/sw_robot/tests/it
  - fuzz/fuzz_targets/urdf.rs
  - fuzz/fuzz_targets/mjcf.rs
  - fuzz/fuzz_targets/sdf.rs
related: [FILE-1, DATA-2, FILE-32]
agents:
  inside: a library, whose robots the pose sets (FILE-31) move and the Robot view (FILE-32) draws
---

A library. Pose sets move its robots (FILE-31), and the Robot view draws them (FILE-32).

- Done: a robot is a tree of parts. A joint is fixed, turns, turns without an end, slides, is a ball or is free. It may
  have limits, and it may follow another joint by a factor and an offset.
- Done: the place of every part follows from the values of the joints. A value beyond a limit is kept and marked. A joint
  without a value is told, and what hangs on it is marked as unknown; it is never taken for 0.
- Done: URDF files are read. A file with xacro in it is refused with the advice to expand it first.
- Done: MJCF files are read, with their classes and the files they include. Angles are in degrees unless the file says
  otherwise. A closed loop is shown open, and that is told.
- Done: SDF files of the versions 1.4 to 1.12 are read, with their frames and the models they include by `model://`.
  Of several models the first is read, or the one that is asked for by name; the others are named.
- Done: a file is refused where it needs something that is not read and the robot would be another one without it: in SDF
  a gearbox or a model from outside the folder, in MJCF a `<replicate>`, `<composite>`, `<flexcomp>` or `<attach>`.
- Done: what a file holds and is not read is listed with its line: colours, masses, motors, sensors, tendons.
- Done: a mesh or an included file has to lie in the folder of the robot. `..`, absolute paths and links that lead out
  are refused with the name of the file.
- A mesh is named with its scale and place and is not opened. One made of numbers in an MJCF file is not shown.
  Nor is a cone, a height map, a polyline or one part of a mesh in an SDF file. Each is told.
