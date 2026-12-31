---
id: AI-45
title: Bytes sent with their length
status: bug
summary: What an agent, a script or the device tree sends to a UART ends with one byte too many, its length.
code:
  - crates/faces/sw_mcp/src/streams.rs
  - crates/domain/sw_script/src/api/mod.rs
  - crates/ui/sw_tree_ui/src/request.rs
related: [AI-11, AI-44, SCR-1]
agents:
  inside: a fault of sending
---

- Seen: `send` of `68656c6c6f0a` to `devices.pw0.uart[1].tx` puts `hello`, a line feed and `06` on the line. The UART panel is
  right: it sends its bytes as they are.
- Cause: a sink of bytes takes them alone (`TailBytes`), as `DynSink` in `wire_weaver_client` sends them. These three write them as a value of
  the sink's type, which has its length behind it.
- Left, first: the text of an approval in `wire_weaver` (`authorize/text.rs`) reads such an item as a value too. With the sender
  put right alone, the text reads "not readable" and the person cannot allow the send.
- Left, then: the three senders, each with a test that looks at the bytes the fake UART got.
