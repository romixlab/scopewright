---
id: TL-381
title: Lanes for a value of any type
status: wip
summary: An enum, a bool, an option, a result, a short array and nested structs in a recorded track each get lanes.
related: [TL-378, TL-383, SCR-12, AI-1]
code:
  - crates/domain/sw_lane_split
  - crates/ui/sw_field_views_ui/src/split
  - crates/contracts/sw_session_api/src/splits.rs
  - crates/commands/sw_commands/src/session/splits.rs
tests:
  - crates/tests/sw_own_types_testkit
  - crates/ui/sw_timeline_ui/tests/it/own_types.rs
  - crates/tests/sw_commands_tests/tests/it/own_types.rs
agents:
  area: views
  can: Choose which parts of a struct, enum or array track get a lane.
  reach: [session.splits.read, session.splits.choose]
  words: [struct, enum, field]
---

The split follows the description of the type that the recording holds, so it works for
the types of any device or program. The timeline draws the numbers that every item has at the same place (TL-378); the
lanes here are the rest. The project keeps one track.

- A plain enum and a bool are a state lane with the variant's name. An enum with fields is a state lane, and under it the
  lanes of the fields of each variant. They are empty, never zero, while another variant holds.
- An option is empty while it is `None`. A result has the lane of its value, and a mark at each error.
- An array of up to 8 places has a lane per place. A longer one and a list show in the card over an item.
- Structs nest up to 6 deep, and a track gets up to 64 lanes. The menu and the info window of the lane name each part
  without a lane, and why.
- The menu of the lane of the items, Split into lanes, shows all, none or some of the parts. `session.splits.choose` does
  the same, `session.splits.read` tells the parts. The choice lies in the saved layout, so undo does not take it back.
- A look (SCR-12), and a type that the app describes itself, come first: such a track is not split.
- A value is drawn to the end of what was recorded, as on the track's own lane.
- Items are read only for a lane on screen, a few per point of it. Where more start in one point, the band is grey and says
  so.

Missing:

- An array of numbers has no heat map: the timeline draws one from sampled grids only.
- An array of 9 to 16 numbers still has a graph per place, as the timeline sets that limit itself.
- A track on another clock than the session's, a compared project, and a type that the file only names are not split.
- With the lane of the items hidden and no graph shown, the lanes split off are hidden too.
- A picture of one lane for an agent, and an exported one, do not draw the lanes split off.
- The web build shows the lanes; it has no menu entry to choose them.
- A choice made by a command in a project that never kept a layout keeps one without the app's fold settings.
