# sw_fake_agent

A program that behaves like an agent in a tile, for the tests of the agent tile (AI-25 to AI-29).

Layer `tests`. Started as `sw_fake_agent --server PROGRAM ARGS...` it draws a recorded screen and says that it works, with
the escape code 7501. It starts `PROGRAM ARGS...` as its MCP server as a real agent does, asks it who it is and prints
the answer. Then it says it
is done and repeats each line typed until `quit CODE`; `leave` closes its server. `sw_fake_agent mcp` is that server: the bridge of `scopewright mcp`.

Its integration tests are the scenarios of the whole path: the tile, the pseudo terminal, the socket and the gate.
