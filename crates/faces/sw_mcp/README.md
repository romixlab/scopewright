# sw_mcp

The MCP face: an agent lists, describes and calls the command API over the Model Context Protocol.

Layer `faces`. `McpFace::serve` runs one MCP session on a byte stream the host hands it (rmcp, JSON-RPC):

- The session joins the actors as an agent, named from the client's `clientInfo` with a `#N` suffix. It takes a
  connection of its own and leaves when the stream ends, which withdraws its pending approvals.
- Every call, a read of a model included, goes through the gate as that agent.
- Eight tools: `guide`, `list`, `describe`, `query` (reads only), `execute`, `batch` (at most 256 calls, in order, stopping
  at the first error), `follow` and `send`. `list` names each area and level of one before its commands.
- The start text and what `guide` answers (`find`, `area`, `topic`) are the crate `sw_guide`. The tests run every worked
  call in them, and hold the start text to 4,096 characters, where a client may cut it. The line for an
  agent on another PC and the project in front follow it.
- `follow` takes a stream's items for up to 30 s or 1000 items. A counted or reliable stream answers each item at
  its position, its gaps and `next`, a cursor a later `follow` gives as `from` to go on without a loss.
- `send` writes up to 256 items into a sink. The gate asks for the open and for each item; the send is one act.
- `describe` answers in short: shapes as text, each shared type once. `full` gives the errors' names and the JSON Schema;
  over the reply's limit it names the types it `left_out`, and `types` gives those (AI-40).
- A command this build refuses carries `not_built` in `list` and first in `describe`, with what works today (AI-39).
- A command is a dotted path: `capture.items`, `devices.pw0.plug.vbus_cycle`, `devices.pw0.uart[0].send`.
- The JSON and the JSON Schema come from the API's model and each device's through `ww_json`. A call is a request
  by path, so nothing is written per command.
- The numbers of recorded data (`capture.*`) have six significant digits (`sw_questions::rounded`). Whole numbers, times
  and every other answer are exact, so an agent gives a setting back as it read it.
- A reply over 64 KiB of JSON is refused, never cut; a page of `list` holds at most 1000 commands and ends before
  that size. The three limits are settings (`sw_settings::McpSettings`).
- A call held for a person's approval sends a progress notification every 5 s naming the approval. A client's
  cancel drops the call and withdraws the approval.

`sw_serve` hosts the face on a local socket and stdio.
