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
  - crates/domain/sw_script/src/start_sample.rhai
  - crates/domain/sw_script_track/src/lib.rs
  - crates/domain/sw_script_track/src/whereabouts.rs
  - crates/domain/sw_commands/src/start_stage.rs
  - crates/domain/sw_scripts/src/entering.rs
  - crates/domain/sw_scripts/src/agreed.rs
  - crates/ui/sw_script_track_ui/src/lib.rs
  - crates/ui/sw_script_track_ui/src/design.rs
  - crates/ui/sw_script_ui/src/start.rs
  - crates/ui/sw_timeline_ui/src/scripts.rs
  - crates/ui/sw_timeline_ui/src/start_script.rs
  - crates/ui/sw_timeline_ui/src/stage.rs
  - crates/product/scopewright/src/start_keeper.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/entries.rs
  - crates/product/scopewright/tests/it/script_track.rs
  - crates/domain/sw_script_rhai/tests/it/start_page.rs
  - crates/product/scopewright/tests/it/start_page.rs
related: [SCR-1, TL-286, AI-1, PLAT-8, PLAT-56]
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
- `scripts.entries.here` tells a script its own entry, as it was met at the start, and where the playhead is, whether the
  timeline plays and how fast now. A script that moves with play asks it and never counts time itself.

A script can be the start page of this PC. The "Start page" menu on the start card opens it for writing ("Design my start
page") and chooses between one's own, the shipped and the plain page.

- The script's tile shows a row for it: "Try" plays the text in the Start page tile, "Use as my start page" copies it to this
  PC. What a start page may not call is marked at its line as the person types, with the reason, and the text is not used.
- It plays without a click, so it may call only a closed list of commands: tracks and data of its own, the view, its tiles and
  built-in analyses. The list is held while it runs, not only by the check. No devices, files, network, sound input, agents or
  other projects.
- Each pass runs in a session of its own that is never saved, within limits of time, memory, tracks and tiles. The page rests
  while nobody sees it.
- A click, a key, a scroll or a drop pauses it. The ways to start stay under it and work the whole time.
- A page that stops leaves the plain page and a line with the script's line and the reason. It starts again when its text
  changes, at Play again, or with the app.
- After two starts with it that reached no working window the plain page shows and says so.
- The choice and the text belong to this PC. No project can set them, so nothing that came with a file runs by itself.
- The web build shows one's own page as off, with the reason.

Missing: scripts prepared ahead of their time, stretches with a layout, tours with captions, test benches and checks with a
report, scripts armed for a live recording, scripts that a
project carries, and the shipped start page as a script: until then a design begins from a small sample.
