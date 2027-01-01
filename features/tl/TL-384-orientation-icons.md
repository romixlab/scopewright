---
id: TL-384
title: A track as an orientation
status: wip
summary: A lane draws a track of quaternions, angles or matrices as small turned models; how the numbers say it is kept with the project.
related: [TL-378, TL-385, DATA-11]
code:
  - crates/domain/sw_data/src/track_settings.rs
  - crates/ui/sw_timeline_ui/src/drawn.rs
tests:
  - crates/domain/sw_data/tests/it/settings.rs
  - crates/domain/sw_entries/tests/it/pages.rs
  - crates/ui/sw_timeline_ui/tests/it/orientation.rs
---

Written, not yet compiled or run.

- "Orientation" in a lane's menu, beside "Draw as", draws the numbers of the track as a row of small models, one at as many
  times as fit. The group Orientation under it says the convention in words and changes the order, the direction, the axis
  that points up and how the sensor sits. Numbers with names that say it, such as `qw, qx, qy, qz`, are drawn so at once.
- The convention is a value of the project at `settings/orientation/<track>`, one for every lane of the track. It is saved with
  the project, and the Data page finds it by its words.
- The models are drawn on the GPU in the timeline, in windows of their own, and in pictures and films. Without a GPU each is
  three axes.
- The lane holds each value until the next one, and shows nothing where samples are missing.

Missing: undo does not take the choice back, and the project does not count it as unsaved. The timeline library writes it under
the app's name, and an undo takes back only what its caller did. Once the library hands the choice to the host,
`Drawn` in `sw_timeline_ui` writes it as the person, at the `TODO(TL-384)` there.
