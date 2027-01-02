---
id: PLAT-79
title: Select anything
status: done
summary: A shape drawn over the whole window picks what lies there for a comment, an agent, a bug report or the clipboard.
code:
  - crates/contracts/sw_areas_api/src/lib.rs
  - crates/commands/sw_commands/src/areas.rs
  - crates/domain/sw_areas/src/store.rs
  - crates/ui/sw_areas_ui/src/menu.rs
  - crates/ui/sw_areas_ui/src/tools.rs
  - crates/ui/sw_timeline_ui/src/selected.rs
  - crates/product/scopewright/src/areas/
  - crates/product/scopewright/src/app/areas.rs
tests:
  - crates/product/scopewright/tests/it/lasso.rs
  - crates/ui/sw_areas_ui/tests/it/
  - crates/ui/sw_timeline_ui/tests/it/selected.rs
  - crates/tests/sw_commands_tests/tests/it/pictures.rs
agents:
  area: views
  can: Look at an area that the person drew around in the window, as a picture and as text.
  reach: [areas.list, areas.look, areas.drop, picture.take]
  lacks: Only the person draws an area or gives one to an agent.
  words: [selection, screenshot, region]
---

- An area is what the person drew around, with its picture and what lay under it as the button was released. It is kept
  while something holds it: the selection, an agent's link, a comment being written, a report.
- `areas.list` and `areas.look` show an agent the areas given to it. `areas.give` is a person's call whatever the policy
  says; `areas.drop` lets an agent go of its own link.
- An agent gets an area without the tiles it does not see by itself (AI-34): blank in the picture, absent from the text.
- At most 32 areas and 32 MiB of pictures are kept. The oldest that nothing but agents' links hold go first.
- One set of tools is in the window's bottom bar, also for the timelines in it. A drawing that lies whole on a timeline's
  lanes is its selection; any other is an area of the window. One selection exists at a time over all windows.
- The menu beside a drawing comments on it, sends it to an agent, prepares a bug report (PLAT-80) or copies its picture. A
  selection of a timeline has the same entries.
- An area for an agent that is still to be started waits for its prompt.
