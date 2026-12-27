---
id: TL-379
title: Small lanes in panels
status: wip
summary: A panel shows a measured value over the last seconds as the timeline draws it, with its lowest and highest value and unit.
code:
  - crates/ui/sw_lane_ui
  - crates/domain/sw_commands/src/panel_lanes.rs
  - crates/ui/sw_panels/src/lanes.rs
related: [REC-25, PWR-2, GPIO-1, DEV-35]
---

A small lane shows the last 8 s from zero. Its lowest and highest value always stand on it with the unit.

- A click shows the same moment on the timeline where it is recorded; elsewhere the lane says that it is not.
- Buttons on hover, and a menu under the right button, choose from zero or fitted, and 8 s, 30 s or 2 min. The layout
  keeps the choice for each lane. What cannot be used stays visible and says why.
- `layouts.panel_lanes` lists the open lanes, `layouts.set_panel_lane` changes one, `view.show_target` shows a moment.
- The values come from the live store (REC-25), also while a recording runs.

Done: the types, the commands with their errors, and the kept choice. Left: the drawing, and the lanes in the panels
Meter, GPIO, the farm and Record.
