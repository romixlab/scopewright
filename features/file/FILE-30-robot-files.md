---
id: FILE-30
title: Robot files
status: wip
summary: A robot is read from its file as a tree of parts and joints, and every part is placed from the values of the joints.
code:
  - crates/foundation/sw_robot
tests:
  - crates/foundation/sw_robot/tests/it
related: [FILE-1, DATA-2]
---

A library so far: no window and no command shows a robot yet.

- Done: a robot is a tree of parts. A joint is fixed, turns, turns without an end, slides, is a ball or is free. It may
  have limits, and it may follow another joint by a factor and an offset.
- Done: the place of every part follows from the values of the joints. A value beyond a limit is kept and marked. A joint
  without a value is told, and what hangs on it is marked as unknown; it is never taken for 0.
