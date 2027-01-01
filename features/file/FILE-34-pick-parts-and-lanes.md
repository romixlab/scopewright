---
id: FILE-34
title: Pick between a robot and its lanes
status: done
summary: A part of a robot and the lanes that move its joint light up together, and a click on one selects the other, in all windows.
code:
  - crates/ui/sw_poses_ui/src/picking.rs
  - crates/ui/sw_timeline_ui/src/lane_list.rs
  - crates/domain/sw_commands/src/session/fields.rs
tests:
  - crates/ui/sw_poses_ui/tests/it/picking.rs
  - crates/ui/sw_timeline_ui/src/lane_list.rs
related: [FILE-32, FILE-31, FILE-35, TL-382, AI-28]
agents:
  area: robots
  can: Select the lanes that move a joint of a robot, so that the Robot view marks its part.
  reach: [view.select, view.get]
  words: [robot, joint, part, select, highlight, lane]
---

- Done: a part under the pointer outlines the lanes of the tracks that move its joint, and lights its row in the list. A fixed
  part stands for the next joint towards the root that moves, and a joint that follows another one for the lanes of its leader.
- Done: a lane under the pointer, its head or its data, lights the part and the row.
- Done: a click on a part selects its lanes in the project's shared view and brings the first in sight. The marked range stays.
  A second click lets go of them.
- Done: a click on the head of a lane, or on its data where the click hits no item, selects the joint. An item selected on such
  a lane does so too.
- Done: a selected joint has its name with "selected" at the part and the word in its row, beside the colour.
- Done: all of it works across the windows of the app, and for a selection that an agent makes with `view.select`.
- Done: a device that was recorded several times has a lane for each take: all of them light up.
