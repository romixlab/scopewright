---
id: AI-28
title: Links and places for agents
status: wip
summary: An agent links to a target as `sw:12/the-reset`, opens views beside its tile and brings an open one to the front.
code:
  - crates/commands/sw_links/src/lib.rs
  - crates/commands/sw_links/src/text.rs
  - crates/commands/sw_links/src/followed.rs
  - crates/commands/sw_layout_commands/src/places.rs
  - crates/ui/sw_agent_ui/src/links.rs
  - crates/ui/sw_timeline_ui/src/shown.rs
  - crates/ui/sw_timeline_ui/src/shown/follow.rs
  - crates/product/scopewright/src/app/placing.rs
  - crates/product/scopewright/src/own_tabs.rs
  - crates/ui/sw_panels/src/opener.rs
  - crates/domain/sw_tiling/src/plan.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/agents.rs
  - crates/ui/sw_timeline_ui/tests/it/shown.rs
  - crates/tests/sw_commands_tests/tests/it/tiles.rs
  - crates/product/scopewright/tests/it/link_chip.rs
agents:
  area: views
  can: Give the person a link that selects and shows a place, and bring an open view to the front.
  reach: [view.link, view.show_link, layouts.reveal]
  words: [show me, jump to, chip]
---

- These links end with the session. Copy link makes one that lasts (PLAT-86).
- `view.link(target, name)` gives `sw:N/the-name`, which the agent writes whole: the chip over it has room for the name
  then. `sw:N` alone is the same link, its chip shorter. The same target keeps its number and takes the new name. At most `LINKS_MAX` per
  session. The sessions number their links together, so a number leads into one project whichever is in front. Numbers are
  never given twice and end with the session. A target the project has not is refused.
- `view.linked(N)` says where it leads and whether the target is gone; `view.show_link(N)` selects it, shows its time and
  its tracks, and opens its device's view for a source. A lane off screen or in a closed group comes on screen.
- A link followed to a place brings the project's timeline to the front, puts the playhead at a moment and lights the
  target for 2 s. A stretch, a lane or a span moves no playhead. A timeline that opens within 5 s takes it still.
- In an agent tile the link is a filled chip with the icon of its kind and its name. A plain click works also while the
  agent's program takes the mouse. Only numbers an open project gave out are chips. The card says what it is, its time and its lane. The pointer
  over it lights the target, and a click shows it. A gone target's chip is grey and does nothing.
- `scopewright:N` as a hyperlink of the terminal does the same. `http` and `https` open the browser; no other scheme does
  anything.
- An agent arranges the tiles of every open project without a question (`layouts.tiles`, PLAT-9). The person is asked
  before it closes, covers, shrinks below half or takes to another window a terminal that is not its own.
- It waits up to 2 s while the person drags a tile or types in one that would move, then says so. The focus stays.
- A notice names the agent and holds Undo. Its changes at most 10 s apart are one notice and one undo.
- `layouts.open_widget` answers the tile's number, and takes any tile of an open project as the anchor and a share of its room.
- `layouts.open_widget` takes a place: beside, left, below, above, or a tab. An agent of a tile gets its own tile as the anchor, and
  beside when it names none; all others get a tab as before.
- `layouts.reveal(widget)` brings an open widget to the front of its page, tab and project, and never raises the window
  over another app. One that is not open is an error.
- A play, a jump, a selection or a range asked for while the timeline is hidden counts at its next tick, and the views linked
  to it in other windows show it (`sw_timeline_ui/src/transport/unseen.rs`).
- Missing: of several timelines of a project the first one found comes to the front, not the active one.
- Missing: a source already open from a menu gets a second view from a link.
- Missing: a whole track and a source get no light in the timeline.
- Missing: a decoder's lane is on no tape, so no link leads to it. The reads of `capture` have it (TL-7).
- Missing: `reveal` finds neither of two equal tiles restored from a saved arrangement.
- An item that came late to its track is shown by the run that holds it, on the lane of the track it came to.
