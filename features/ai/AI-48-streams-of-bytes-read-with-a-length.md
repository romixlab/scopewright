---
id: AI-48
title: Streams of bytes read with a length
status: bug
summary: An item of a stream of plain bytes is read as if its length stood behind it, so its last byte is lost or it is unreadable.
code:
  - crates/faces/sw_mcp/src/streams.rs
  - crates/domain/sw_script/src/api/mod.rs
  - crates/ui/sw_tree_ui/src/stream.rs
related: [AI-11, AI-45, SCR-1]
agents:
  inside: a fault of reading
---

- Found by reading the code, not seen: no device known to the app has a stream of `Vec<u8>`. `rx` of a UART has chunks with a
  time, and a console sends its bytes one by one.
- Cause: such an item comes as its bytes alone, as `wire_weaver` decodes it. `follow`, the streams of a script and the device tree
  read it as a value, which has its length behind it. It is AI-45 the other way round.
- Left: one function beside `sw_tree::value::encode_item` for the three, and a fake device with such a stream for the tests.
