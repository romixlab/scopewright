---
id: PLAT-78
title: A data folder of its own
status: testing
summary: "`scopewright --data FOLDER` keeps the window's state, logs and unsaved projects in that folder."
code:
  - crates/product/scopewright/src/cli.rs
  - crates/product/scopewright/src/desktop.rs
tests:
  - crates/product/scopewright/src/desktop.rs
related: [PLAT-18, PLAT-52]
agents:
  area: project
  can: Start the app with a data folder of its own, so its window, logs and unsaved projects stay apart.
  reach: [scopewright --data]
  lacks: The settings files and the projects folder stay shared.
  words: [preview, profile, second instance]
---

- Two builds that share one folder can meet files the other cannot read: a log or a project written by the newer one is
  refused by the older. A preview starts with a folder of its own.
- In the folder: `app.ron` (window, tiles, settings kept by the app), `logs`, `library`, `untitled`. The settings files
  of PLAT-18 and the person's projects folder stay shared.
- It is an option, not a variable: a program started in an agent's tile does not inherit it.
- Missing: a restart from the update badge starts without the option.
