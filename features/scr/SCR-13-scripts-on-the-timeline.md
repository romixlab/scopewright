---
id: SCR-13
title: Scripts on the timeline
status: wip
summary: Play starts a script as it crosses its place on the timeline, once the person agreed to what the scripts do.
code:
  - crates/contracts/sw_items/src/script_entry.rs
  - crates/contracts/sw_script_api/src/entries.rs
  - crates/contracts/sw_script_api/src/start.rs
  - crates/domain/sw_session/src/items/entries.rs
  - crates/domain/sw_script/src/unasked.rs
  - crates/domain/sw_script_track/src/lib.rs
  - crates/domain/sw_scripts/src/entering.rs
  - crates/domain/sw_scripts/src/agreed.rs
  - crates/ui/sw_script_track_ui/src/lib.rs
  - crates/ui/sw_timeline_ui/src/scripts.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/entries.rs
  - crates/product/scopewright/tests/it/script_track.rs
related: [SCR-1, TL-286, AI-1, PLAT-8]
---

A script of the project is put at a time from a lane's menu, "Run a script here". The Scripts lane shows a flag there with its
name and how it went. Only play starts it: a cursor that is set, a jump and a pause start nothing.

- The session starts the scripts, not a frame of the window: the timeline tells it how it plays. A script starts also while the
  timeline is hidden, and its flag says how late it started. Measured on a loaded PC on 27 Dec 2026, over 40 starts: 8 ms from the call to the
  script's first printed line (the median), 39 ms at worst.
- The first play by the person waits for a card that lists what the scripts do. "Run them" agrees on this PC. Another text,
  place, time or setting of a script that drives a device asks again. "Play without them" switches the scripts off.
- An agent's play runs the scripts with the agent's own permissions, and needs no card.
- A project whose scripts are not known on this PC plays and starts nothing until the person agreed.
- A script that drives a device runs only forwards at 1x.
- Scripts that start each other over and over are switched off.
- An entry is an item of the project: undone as any edit. A version that keeps scripts at paths but does not know entries
  saves the project without losing them. v0.37.0-beta.2 and older refuse a project with any script (SCR-1).
- `scripts.entries` has the same for agents and scripts: `list`, `put`, `change`, `remove`, `check`, `run`, `stop_all`. Only the
  person agrees and switches.

Missing: scripts prepared ahead of their time, stretches with a layout, tours with captions, test benches and checks with a
report, scripts armed for a live recording, scripts that a project carries, and the start page as a script.
