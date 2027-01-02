---
id: TL-384
title: A track as an orientation
status: wip
summary: A lane draws a track of quaternions, angles or matrices as small turned models; how the numbers say it is kept with the project.
related: [TL-378, TL-385, TL-386, DATA-11]
code:
  - crates/domain/sw_data/src/track_settings.rs
  - crates/commands/sw_commands/src/edits_for.rs
  - crates/commands/sw_commands/src/session/orientations.rs
  - crates/ui/sw_timeline_ui/src/convention.rs
  - crates/ui/sw_timeline_ui/src/drawn.rs
tests:
  - crates/domain/sw_data/tests/it/settings.rs
  - crates/domain/sw_entries/tests/it/pages.rs
  - crates/ui/sw_timeline_ui/tests/it/orientation.rs
  - crates/tests/sw_commands_tests/tests/it/orientations.rs
agents:
  inside: what the numbers of a track mean as an orientation, which the view of TL-385 shows
---

Written, not yet compiled or run.

- "Orientation" in a lane's menu, beside "Draw as", draws the numbers of the track as a row of small models, one at as many
  times as fit. The group Orientation under it says the convention in words and changes the order, the direction, the axis
  that points up and how the sensor sits. Numbers with names that say it, such as `qw, qx, qy, qz`, are drawn so at once.
- The convention is a value of the project at `settings/orientation/<track>`, one for every lane of the track. It is saved with
  the project, and one undo of the person who chose it takes it back. The Data page finds it by its words.
- `session.orientations` reads, sets and takes away the convention by command: the form with where each number is read, the
  direction, the axis that points up, and the mounting as roll, pitch and yaw. `set` refuses numbers the track does not have.
- The models are drawn on the GPU in the timeline, in windows of their own, and in pictures and films. Without a GPU each is
  three axes.
- The lane holds each value until the next one, and shows nothing where samples are missing.
