---
id: SCR-1
title: Scripting and a CLI
status: planned
later: true
summary: Scripts and a command line drive Scopewright through the command API, over one connection that stays open.
related: [AI-1, AI-6]
---

A script calls the commands of `sw_api` and nothing beside them, so effects, approvals, undo and the Who track apply
to it as to an agent. Its actor is a tool. A program outside opens one connection to `api.sock`, keeps it, and makes
many calls and streams on it (`sw_client`).
