---
id: SCR-1
title: Scripting and a CLI
status: planned
later: true
summary: Rhai scripts in the app and a command line drive Scopewright through the command API.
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
