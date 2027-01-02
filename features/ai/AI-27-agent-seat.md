---
id: AI-27
title: Agent bound to its tile
status: wip
summary: A random token in the program's environment binds its connection to its tile and name; each call names the open project it is for.
code:
  - crates/domain/sw_agent/src/token.rs
  - crates/commands/sw_commands/src/seats.rs
  - crates/commands/sw_commands/src/working.rs
  - crates/commands/sw_commands/src/reaching.rs
  - crates/domain/sw_actors/src/registry.rs
  - crates/faces/sw_serve/src/greeting.rs
  - crates/faces/sw_serve/src/bridge.rs
  - crates/faces/sw_serve/src/host.rs
  - crates/faces/sw_mcp/src/server.rs
  - crates/faces/sw_mcp/src/projects.rs
tests:
  - crates/faces/sw_serve/tests/it/bridge.rs
  - crates/tests/sw_fake_agent/tests/it/binding.rs
  - crates/faces/sw_mcp/tests/it/opening.rs
  - crates/faces/sw_mcp/tests/it/projects.rs
  - crates/tests/sw_commands_tests/tests/it/agents.rs
  - crates/tests/sw_commands_tests/tests/it/ended.rs
agents:
  area: agents
  can: Work in any open project by its number, and choose the default one of your calls.
  reach: [session.list, session.attach]
  words: [switch project, several projects]
---

- `SCOPEWRIGHT_WINDOW` and `SCOPEWRIGHT_TILE` reach `scopewright mcp` through the agent's environment. The token is 128
  random bits, new for each start, never an argument, never saved, never in a log or a `Debug`.
- The bridge sends the token as one line before the first MCP message. A client without one is served as before.
- A right token: the actor has the tile's name as given ("Claude 2"). Several connections of one program are the same actor.
- An agent works in every open project, unasked. `query`, `execute`, `follow`, `send` and `batch` take `project`, the
  session's number; a batch takes it for all its calls and for each. The answer says which project it acted on.
- A call without `project` goes to the agent's default: the project in front as its program started. The default never
  follows the person's focus. `session.attach` changes it, unasked; what the agent opens, makes or compares does not.
- Once the default closed, such a call runs nowhere, also when one project alone is open. The refusal lists the open
  projects by number and name. Only `session.list`, `attach`, `open`, `new`, `demo`, `actors.me`, `stop` and `revoke`
  need no project.
- The project of a call is fixed once, before the gate asks anybody (`sw_commands/src/working.rs`). The command runs in
  that project or nowhere, whatever closes, comes to the front or is attached to meanwhile.
- A call that waits ends once its project closes, and so does an agent's stream. Neither goes on in the project that takes its
  place. That holds for a save, a rename, a recording, a decoder, the start of a script and a second close too.
- An agent whose program ended has no default, and the project in front is never taken for one.
- A script starts in the project its call was for, has a default of its own and ends with the project it started in.
- Several agents work in different projects at once, each with its own default.
- To load a layout or change what all projects share, an agent asks the person only while another project records (AI-3).
- Agents and scripts leave a quarter of `session.open_max` to the person, at least one, so one more project opens for them.
- A variable that is empty, or left as its own name (`$SCOPEWRIGHT_TILE`), counts as not set. Gemini hands on an unset one
  like that.
- A wrong token, or one of a program that ended, is refused: the connection closes and no actor joins.
- At the end of the program its connections close, its running calls stop and its actor leaves.
- A stop holds for the tile and the name. The agent of another tile that gets the name later is not stopped.
- A stop is no wall against the program itself: a child that starts `scopewright mcp` without the token joins as a client
  of no tile. The policy asks the person about its calls as about any client's. Clients of no tile count as one (AI-3).
- A token gives no right beyond the tile's name and place: the policy asks the person as for any agent (AI-3).
- The card of the tile's light lists the projects the agent worked in (AI-30).
- Missing: the pointer over the actor in the Agents panel lights its tile.
- The first request joins the actor: `initialize`, or since MCP 2026-07-28 `server/discover` or a call.
