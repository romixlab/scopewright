---
id: AI-27
title: Agent bound to its tile
status: wip
summary: A random token in the program's environment binds its connection to the tile, the tile's project and the tile's name.
code:
  - crates/domain/sw_agent/src/token.rs
  - crates/domain/sw_commands/src/seats.rs
  - crates/domain/sw_actors/src/registry.rs
  - crates/faces/sw_serve/src/greeting.rs
  - crates/faces/sw_serve/src/bridge.rs
  - crates/faces/sw_serve/src/host.rs
  - crates/faces/sw_mcp/src/server.rs
tests:
  - crates/faces/sw_serve/tests/it/bridge.rs
  - crates/tests/sw_fake_agent/tests/it/binding.rs
  - crates/domain/sw_commands/tests/it/agents.rs
---

- `SCOPEWRIGHT_WINDOW` and `SCOPEWRIGHT_TILE` reach `scopewright mcp` through the agent's environment. The token is 128
  random bits, new for each start, never an argument, never saved, never in a log or a `Debug`.
- The bridge sends the token as one line before the first MCP message. A client without one is served as before.
- A right token: the actor has the tile's name as given ("Claude 2") and acts on the tile's project, whichever is in
  front. Several connections of one program are the same actor.
- A wrong token, or one of a program that ended, is refused: the connection closes and no actor joins.
- At the end of the program its connections close and its actor leaves.
- A token gives no right beyond the tile's name, project and place: the policy asks the person as for any agent (AI-3).
- Missing: the pointer over the actor in the Agents panel lights its tile.
