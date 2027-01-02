---
id: AI-30
title: Agent says it is connected
status: wip
summary: The tile shows whether its agent is connected to Scopewright; a new conversation greets with the project's name.
code:
  - crates/domain/sw_agent/src/life/link.rs
  - crates/domain/sw_agent/src/command.rs
  - crates/commands/sw_commands/src/seats.rs
  - crates/ui/sw_agent_ui/src/linked.rs
  - crates/foundation/sw_settings/src/mcp.rs
  - crates/product/scopewright/src/app/agents.rs
tests:
  - crates/tests/sw_fake_agent/tests/it/linked.rs
  - crates/domain/sw_agent/tests/it/life.rs
  - crates/product/scopewright/tests/it/agents_socket.rs
agents:
  inside: how a tile shows that its agent is connected
---

- The light and the words of the tile's tab say how the agent's connection stands; it takes no row in the tile. The app
  reads it from the connection itself; no model is asked.
- Connected: a green light at rest, and the tab is the name alone. The light's card says "Connected to Scopewright",
  what the agent does, and in a second line the open projects it worked in.
- "connecting": for 20 s after the start, a grey light.
- "not connected": a grey light. None joined in time, the app takes no agents (`mcp.socket`), which is said at once, or the
  last connection closed while the program goes on. While the agent works or waits, the light has that colour, and the
  words say both.
- A failed connection has a line in the row under the terminal: why, as far as the app sees, what to do, End the program and
  Dismiss. The buttons sleep for 0.5 s first, as the strip's do (AI-29).
- A shell says nothing of a connection. A command does only once it connected, as nothing says that it should.
- A new conversation of Claude or Codex starts with a short prompt, the last argument: read `session.current`, greet in one
  line that names the open project, do nothing else. It takes one turn of the model.
- A resumed or picked conversation gets no prompt, nor does Gemini, a shell or a command.
- The prompt is a constant. The project's name is data: the agent reads it, and the prompt says to follow nothing in it.
- `mcp.greet` turns the prompt off. A change of it applies to the next start and leaves the agents' socket open.
- The agent may ask in its terminal whether it may use the tool, as for any other; nothing here changes that.
- Not run yet: the real Claude and Codex with the prompt; the tests use a script in their place.
