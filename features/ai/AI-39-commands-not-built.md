---
id: AI-39
title: Commands not built are marked
status: done
summary: A command of the contract this build refuses is marked in list and in the first line of describe, with what works today.
tests:
  - crates/faces/sw_mcp/tests/it/unbuilt.rs
agents:
  inside: how a command that is not built is marked in the lists
---

`refused_unbuilt!` (`sw_commands/src/unbuilt.rs`) refuses the call and submits the mark in one place, so building the
command removes both. A test calls every command of the app with its least arguments and compares those that answer
`Unimplemented` with the marks. The refusal of a call carries the same words. A device's own commands are not marked:
only the device knows them.
