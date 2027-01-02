---
id: TL-379
title: Small lanes in panels
status: done
summary: A panel shows a measured value over the last seconds as the timeline draws it, with its lowest and highest value and unit.
code:
  - crates/ui/sw_lane_ui
  - crates/commands/sw_layout_commands/src/panel_lanes.rs
  - crates/ui/sw_panels/src/lanes.rs
related: [REC-25, PWR-2, GPIO-1, DEV-35]
agents:
  area: views
  can: List the small lanes of the open panels, and choose how each is shown.
  reach: [layouts.panel_lanes, layouts.set_panel_lane]
  words: [sparkline, meter]
---

A small lane shows the last 8 s from zero. Its lowest and highest value always stand on it with the unit.

- A click shows the same moment on the timeline where it is recorded; elsewhere the lane says that it is not.
- Buttons on hover, and a menu under the right button, choose from zero or fitted, and 8 s, 30 s or 2 min. The layout
  keeps the choice for each lane. What cannot be used stays visible and says why.
- `layouts.panel_lanes` lists the open lanes, `layouts.set_panel_lane` changes one, `view.show_target` shows a moment.
- The values come from the live store (REC-25), also while a recording runs.

The panels Meter, GPIO and Record and the farm draw their values so. A lane whose highest and lowest value read the same
says it once. A hidden panel's lanes stay listed while it is open.
