---
id: SCR-12
title: Looks as scripts
status: wip
summary: A script of the project says how the items of a track are shown, in its lane and in the card over an item.
code:
  - crates/domain/sw_script/src/look.rs
  - crates/domain/sw_script_rhai/src/look.rs
  - crates/domain/sw_script_process/src/look.rs
  - crates/domain/sw_looks/src/lib.rs
  - crates/domain/sw_session/src/looks.rs
  - crates/contracts/sw_session_api/src/looks.rs
  - crates/commands/sw_commands/src/session/looks.rs
  - crates/ui/sw_timeline_ui/src/lane_looks.rs
tests:
  - crates/domain/sw_script_rhai/tests/it/looks.rs
  - crates/domain/sw_looks/tests/it/main.rs
  - crates/tests/sw_commands_tests/tests/it/looks.rs
  - crates/ui/sw_timeline_ui/tests/it/looks.rs
related: [SCR-1, SCR-4, DEC-6, AI-1]
agents:
  area: scripts
  can: "Show the items of a track by a script: label, colour, row and card."
  reach: [scripts.create, session.looks.choose, session.looks.list, session.looks.clear]
  words: [custom look, format]
---

A script with the use `Look` has `show(item)`, which gives a map: label, short label, colour, row, value, severity and the
lines of the card. Its optional `summary(items, count)` gives the lines of the card over a group.

- It has no commands and keeps nothing between items. It runs in the process of its own that scripts have, with tighter
  limits of steps, memory and time.
- A lane asks for items in batches and never waits. It shows the plain fields until the answer is there, and keeps answers
  until the text changes. A picture of a lane waits for them.
- A look that fails or passes a limit shows the plain fields and says why on its lane. It runs again once its text changes or
  it is chosen again. The other tracks it shows go on.
- Colours are names of the theme. What a script returns is cut to limits, and its texts are cleaned.
- It is chosen per track in the lane's menu under Look, or with `session.looks.choose`. The choice is kept with the project
  and undone as any edit. `session.looks.list` tells whether each look works.
- In a project from someone else it waits for a first Run by the person.

Missing: the lanes of a compared project, the event table and the lists that agents read show the plain fields. Looks in
Python, Rust or WebAssembly come with the modules, over the same contract.
