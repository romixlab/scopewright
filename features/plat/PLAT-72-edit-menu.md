---
id: PLAT-72
title: Edit menu
status: done
summary: The top bar's Edit menu opens the Agents window and Settings.
code:
  - crates/product/scopewright/src/edit.rs
  - crates/ui/sw_actors_ui/src/lib.rs
tests:
  - crates/product/scopewright/tests/it/agents.rs
media:
  - crates/product/scopewright/tests/snapshots/agents_window.png
related: [AI-3, PLAT-21]
agents:
  inside: where the menu has the Agents window and the settings
---

- Edit, Agents opens and closes a floating window with the Agents panel: the waiting calls with their answers, actors,
  grants, the policy and the stop. The Agents widget shows the same in the centre, from the open-widget menu.
- The window is as large as its content and follows it; past the OS window's size the panel scrolls.
- Edit, Settings runs the shell's own Settings action, as File, Settings does.
- While calls wait, the bottom bar counts them; a click there opens the Agents window. The entry keeps its place for 10 s
  after the last call ended, so a late click opens nothing else.
