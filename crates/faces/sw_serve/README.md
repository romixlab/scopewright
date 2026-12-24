# sw_serve

The hosts of the MCP face: the local socket of a running app, and the bridge from stdio to it.

Layer `faces`.

- `McpHost` serves a `sw_mcp::McpFace` on a socket, on a thread of its own. Each window takes the lowest free number
  from 1 to 8 and holds a lock file for it, so a socket a crashed window left is replaced and a live one never is.
- `stdio` and `bridge` copy an agent's stdin and stdout to a window's socket: `scopewright mcp`.

Who gets in:

- The folder has mode 0700 and the socket 0600. `ww_local_socket` checks the peer's user at each accept.
- Any program of the same user may connect. What it may do is for the gate: every connection is an agent actor, and
  the policy holds what acts on a device for the person.
- Agents that a tile started on another PC (AI-32) connect by TCP on this PC's tailnet address. The port is open only while
  one runs, and both ends prove that they know the tile's token before anything else is read.
- The bridge holds no session and no right of its own.
- At most 32 sessions of this PC and 32 of other PCs are open at once, 8 of one tile. The host closes one more unanswered.

The log names a connection by its process id and never holds a message's content.

Not written yet: a session without a window, `scopewright serve` (AI-6).
