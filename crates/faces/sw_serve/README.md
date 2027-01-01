# sw_serve

The ways in to a running app on this PC: its two local sockets, and the bridge from stdio to one of them.

Layer `faces`.

- `McpHost` serves a `sw_mcp::McpFace` on `mcp_N.sock` and the command API on `api_N.sock`, on a thread of its own. Each window takes the lowest free number
  from 1 to 8 and holds a lock file for it, so the sockets a crashed window left are replaced and a live one never is.
- `stdio` and `bridge` copy an agent's stdin and stdout to a window's socket: `scopewright mcp`.
- `own_bridge` is the same way for `scopewright call`, over pipes in memory: one way in, one gate (AI-49).

Who gets in:

- The folder has mode 0700 and each socket 0600. `ww_local_socket` checks the peer's user at each accept.
- Any program of the same user may connect. What it may do is for the gate: every connection is an agent actor, and
  the policy holds what acts on a device for the person.
- Agents that a tile started on another PC (AI-32) connect by TCP on this PC's tailnet address. The port is open only while
  one runs, and both ends prove that they know the tile's token before anything else is read.
- A program on `api_N.sock` says a hello first (`sw_client::hello`). With the token of a running tile it is that tile's
  agent; without one it is an actor of its own, of the kind agent. Its actor, project and trace are written into every call
  here: what a message says about its caller is not read.
- The bridge holds no session and no right of its own.
- At most 32 sessions of this PC and 32 of other PCs are open at once, 8 of one tile. The host closes one more unanswered.
- At most 32 programs are connected to the command API, each with 32 requests of which 16 run at once, and 16 more at
  devices. One more is told that the window is full.

The log names a connection by its process id and never holds a message's content.

Not written yet: a session without a window, `scopewright serve` (AI-6).
