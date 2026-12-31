---
id: AI-1
title: Command API
status: done
summary: Every action is a command of one wire_weaver API (`sw_api`), with a typed input, a typed result and an effect.
code:
  - crates/contracts/sw_api/schema
tests:
  - crates/contracts/sw_api/tests/it
related: [AI-7]
agents:
  inside: the command API that every other ability is made of
---

The panels, the palette, the command line and MCP all call it (`sw_commands`). The shared types (`sw_api_types`), the
seven areas' traits (`crates/contracts/sw_*_api`) and the root `ScopewrightApi` with the device mounts. A JSON round
trip checks every command, and `sw_api/schema/` holds their schema (`sw_api/tests/it`). `sw_commands` serves the root
behind the gate (`Served`) and mounts devices by role (`devices.<role>`, a mount slot of it as
`devices.<role>.<slot>`: DEV-40); the areas it does not serve yet are AI-7.
