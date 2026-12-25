---
id: SCR-1
title: Scripting and a CLI
status: wip
summary: Rhai scripts in the app and a command line drive Scopewright through the command API.
code:
  - crates/contracts/sw_script_api/src/lib.rs
  - crates/domain/sw_script/src/run.rs
  - crates/domain/sw_script_rhai/src/lib.rs
  - crates/domain/sw_commands/src/scripts.rs
  - crates/ui/sw_script_ui/src/view.rs
tests:
  - crates/domain/sw_script_rhai/tests/it/gate.rs
  - crates/domain/sw_script_rhai/tests/it/limits.rs
related: [AI-1, AI-6, SCR-3, SCR-4, SCR-5, DEC-6]
---

The app does not give the commands a language yet, so it runs no script and every command of `scripts` says so.

A script calls the commands of `sw_api` and nothing beside them, so effects, approvals, undo and the Who track apply
to it as to an agent. Its actor is a tool.

- The engine is Rhai, part of the binary, so nothing is installed. A checker finds wrong command names, argument
  counts and units before the run.
- Python is not brought into the app; it drives the app from outside (SCR-3).
- Rights come from who started a script or a program, never from the script. One an agent started has that agent's
  permissions, inside the app and outside.
- What a person's own script may do is a setting. The default: everything the person may, after one look at the list
  of what it will touch, shown again when the list grows.
- What happens to the device when a script stops or fails is a setting. The default: the script's `on_end` runs, then
  the app lists what is still on, with a button to switch it off.
- Nothing starts a script by itself: not the app's start, not opening a project, not connecting a device.
- Scripts live in the project, with copies in a folder of the person's library.
- On the web the editor and the checker work; Run is disabled with the reason.

A script is untrusted input. Its steps, the memory of a text, a list and a map, the depth of its calls, its printed lines
and the time of its `on_end` each have a limit, and reaching one is an error with its line. It has no files, no
network, no import and no `eval`.

Works: the commands of `scripts`, the check, a run through the gate, its output and its end. Missing: the tile, the
scripts saved with the project (their item `ProjectScript` exists), the stored list a person saw, a run on the demo, the
values from before a run put back, the commands `capture.create_tracks`, `save_span` and `wait_item`, and the command line.
