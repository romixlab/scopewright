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
related: [FILE-1, DATA-2]
---

A library so far: no window and no command shows a robot yet.

- Done: a robot is a tree of parts. A joint is fixed, turns, turns without an end, slides, is a ball or is free. It may
  have limits, and it may follow another joint by a factor and an offset.
- Done: the place of every part follows from the values of the joints. A value beyond a limit is kept and marked. A joint
  without a value is told, and what hangs on it is marked as unknown; it is never taken for 0.
- Done: URDF files are read. A file with xacro in it is refused with the advice to expand it first.
- Done: what a file holds and is not read is listed with its line: colours, masses and more.
- Done: a mesh has to lie in the folder of the robot. `..`, absolute paths and links that lead out
  are refused with the name of the file.
- A mesh is named with its scale and place and is not opened.
