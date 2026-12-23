---
id: SCR-1
title: Scripting and a CLI
status: planned
later: true
summary: Scripts in the app and a command line drive Scopewright through the command API.
related: [AI-1, AI-6, SCR-3]
---

A script calls the commands of `sw_api` and nothing beside them, so effects, approvals, undo and the Who track apply
to it as to an agent. Its actor is a tool.

- The engine is part of the binary, so nothing is installed. It is either Rhai or Roto.
- Python is not brought into the app; it drives the app from outside (SCR-3).
