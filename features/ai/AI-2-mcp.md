---
id: AI-2
title: MCP
status: done
summary: An agent lists, describes, queries, executes and batches commands of the command API over MCP by dotted path, devices included.
tests:
  - crates/faces/sw_mcp/tests/it
agents:
  inside: the tools an agent already works with
---

The schema and the JSON come from the API's model through `ww_json`, nothing per command. Each session is an agent
actor, and every call goes through the gate as it. A held call reports its approval as progress, and a reply over 64 KiB
is refused (`sw_mcp/tests/it`). A page of the list holds up to 1000 commands, a batch up to 256 calls; the three limits
are settings (`sw_settings::McpSettings`). A batch stops at the first call that fails: one that does not run, and one that
answers an error; `failed` holds its place and the error. The numbers of recorded data
(`capture.*`) have six significant digits (`sw_questions::rounded`); whole numbers, times and every other answer are exact.
