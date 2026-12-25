---
id: AI-27
title: Agent bound to its tile
status: wip
summary: A random token in the program's environment binds its connection to its tile, with the tile's project and name.
code:
  - crates/domain/sw_agent/src/token.rs
  - crates/domain/sw_commands/src/seats.rs
  - crates/domain/sw_commands/src/reaching.rs
  - crates/domain/sw_actors/src/registry.rs
  - crates/faces/sw_serve/src/greeting.rs
  - crates/faces/sw_serve/src/bridge.rs
  - crates/faces/sw_serve/src/host.rs
  - crates/faces/sw_mcp/src/server.rs
tests:
  - crates/faces/sw_serve/tests/it/bridge.rs
  - crates/tests/sw_fake_agent/tests/it/binding.rs
  - crates/faces/sw_mcp/tests/it/opening.rs
  - crates/tests/sw_commands_tests/tests/it/agents.rs
---

- `SCOPEWRIGHT_WINDOW` and `SCOPEWRIGHT_TILE` reach `scopewright mcp` through the agent's environment. The token is 128
  random bits, new for each start, never an argument, never saved, never in a log or a `Debug`.
- The bridge sends the token as one line before the first MCP message. A client without one is served as before.
- A right token: the actor has the tile's name as given ("Claude 2") and acts on the tile's project, whichever is in
  front. Several connections of one program are the same actor.
- It stays on that project: `session.attach` to another one is refused. What it opens, makes or compares does not move it.
- It colours its tile's project alone. To load a layout or set how a sound card records, which all projects share, it asks
  the person (`sw_commands/src/reaching.rs`).
- Agents and scripts leave a quarter of `session.open_max` to the person, at least one, so one more project opens for them.
- A variable that is empty, or left as its own name (`$SCOPEWRIGHT_TILE`), counts as not set. Gemini hands on an unset one
  like that.
- A wrong token, or one of a program that ended, is refused: the connection closes and no actor joins.
- At the end of the program its connections close, its running calls stop and its actor leaves.
- A stop holds for the tile and the name. The agent of another tile that gets the name later is not stopped.
- A stop is no wall against the program itself: a child that starts `scopewright mcp` without the token joins as a client
  of no tile. The policy asks the person about its calls as about any client's.
- A token gives no right beyond the tile's name, project and place: the policy asks the person as for any agent (AI-3).
- The light in the tile's tab names the project the token bound the agent to (AI-30).
- Missing: the pointer over the actor in the Agents panel lights its tile.
- The first request joins the actor: `initialize`, or since MCP 2026-07-28 `server/discover` or a call.
