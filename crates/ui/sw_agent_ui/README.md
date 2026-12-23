# sw_agent_ui

The agent tile (AI-25): an agent's program in a terminal, its start and end, the approvals it waits for (AI-29).

Layer `ui`. What runs, how it starts and which token it gets is `sw_agent`; the screen is `ve_terminal`, the program
runs in `ve_pty`. The area an agent talks in is behind one trait, `Area`, so another view of an agent can take the
terminal's place and keep the rest of the tile.
