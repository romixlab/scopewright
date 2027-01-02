---
id: TL-389
title: Lanes arranged by command
status: wip
summary: Commands order, size, hide and pin the lanes of the timeline, and put a logic recording among the other lanes.
related: [TL-381, PLAT-9, LA-4, AI-1]
code:
  - crates/domain/sw_lane_split/src/arrange
  - crates/contracts/sw_session_api/src/lanes.rs
  - crates/commands/sw_commands/src/session/lanes.rs
  - crates/commands/sw_commands/src/arranged.rs
  - crates/ui/sw_timeline_ui/src/arranged.rs
  - crates/ui/sw_timeline_ui/src/logic_rows/banks.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/lanes_arranged.rs
  - crates/ui/sw_timeline_ui/tests/it/lanes_arranged.rs
agents:
  area: views
  can: Order, size, hide, show and pin the lanes of the timeline, also those of a logic recording.
  reach: [session.lanes]
  lacks: Signals with scopes or buses stand after the other lanes.
  words: [arrange, height, move, reorder, visible]
---

- `session.lanes.list` tells the lanes from the first to the last: the track, the name, the size that was set, and
  whether each shows and is pinned.
- `session.lanes.place` puts lanes first, last, or before or after another one. Next to a lane they join its group. With
  `First` and `Last` a lane stays in its group, and under the lane it was made from.
- `session.lanes.size` sets the height of a lane, or its width while time runs down. `show` and `pin` do what the menu
  of the lane does.
- An edit shows at once in each open timeline of the project, and the project keeps it in its layout. As with a drag,
  undo does not take it back. All lanes of an earlier `list`, placed `First`, put that order back.
- The lines of a logic recording are one lane, which stands at the place of its track in that order. One that was never
  placed stands before the other lanes.

Missing:

- The signals of a recording with scopes, buses or more than 256 lines have a lane each. The timeline widget places
  these after the other lanes, and nothing moves them: its layout has no place for them.
- A logic recording cannot be dragged by its head. Lanes can be dragged past it.
