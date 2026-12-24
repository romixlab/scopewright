---
id: SCR-1
title: Scripting and a CLI
status: wip
summary: Rhai scripts in the app and a command line drive Scopewright through the command API.
code:
  - crates/contracts/sw_script_api/src/lib.rs
  - crates/domain/sw_script/src/run.rs
  - crates/domain/sw_script/src/check.rs
  - crates/domain/sw_script_rhai/src/lib.rs
  - crates/domain/sw_link/src/script/mod.rs
  - crates/domain/sw_commands/src/scripts.rs
  - crates/ui/sw_script_ui/src/tile.rs
  - crates/product/scopewright/src/script_cli.rs
tests:
  - crates/domain/sw_link/tests/it/script.rs
  - crates/domain/sw_script_rhai/tests/it/gate.rs
  - crates/domain/sw_script_rhai/tests/it/limits.rs
  - crates/domain/sw_commands/tests/it/made/mod.rs
  - crates/domain/sw_commands/tests/it/save_span.rs
  - crates/domain/sw_commands/tests/it/wait_item.rs
  - crates/ui/sw_script_ui/tests/it/tile.rs
  - crates/product/scopewright/tests/it/script_cli.rs
related: [AI-1, AI-6, SCR-3, SCR-4, SCR-5, DEC-6]
---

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

- A script writes the unit of a quantity; a plain number is refused. A wrong argument says what it takes and what came.
- The check finds wrong names, units and arguments and lists every command a script can reach. Before a first run a card
  shows that list, marked where the list grew.
- Completion and help come from the command table of the open project, so a device's commands are in them.
- A script and an agent make tracks, append values, save a span of time as a tape of its own and wait for an item. Made
  tracks save with the project. A saved span that does not fit the session's RAM limit spills it to disk, or is
  refused without one, so it never ends a recording.
- What scripts and agents append and save as a span has one limit per session: 4 GiB, or a quarter of the RAM limit where
  the session drops its oldest data. What goes past it is refused before it is written.
- After a run, properties go back to their value from before by the setting, and the tile lists what is still on.
- A long output continues in a file under the session's folder.
- `scopewright script check` and `script test` check a script and run it on the demo dongle, without a window.

Missing: `script run` against an open window (SCR-3), an undo of made tracks (SCR-8) and of a saved span
after a save, and spectrograms, keyed states and byte tracks in a saved span.
