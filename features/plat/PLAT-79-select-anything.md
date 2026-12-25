---
id: PLAT-79
title: Select anything
status: wip
summary: A rectangle, a lasso or a stroke works over the whole window, and what it picks goes to a comment, an agent, a bug report or the clipboard.
code:
  - crates/contracts/sw_areas_api/src/lib.rs
  - crates/domain/sw_commands/src/areas/mod.rs
  - crates/domain/sw_commands/src/areas/store.rs
  - crates/ui/sw_areas_ui/src/menu.rs
  - crates/ui/sw_areas_ui/src/tools.rs
tests:
  - crates/domain/sw_commands/tests/it/pictures.rs
---

- An area is what the person drew around, with its picture and what lay under it as the button was released. It is kept
  while something holds it: the selection, an agent's link, a comment being written, a report.
- `areas.list` and `areas.look` show an agent the areas given to it. `areas.give` is a person's call whatever the policy
  says; `areas.drop` lets an agent go of its own link.
- At most 32 areas and 32 MiB of pictures are kept. The oldest that nothing but agents' links hold go first.
- Planned: one set of tools in the window's bottom bar, the menu beside a drawing, the same entries on a timeline's
  selection.
