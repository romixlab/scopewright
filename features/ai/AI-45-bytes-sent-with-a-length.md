---
id: AI-45
title: Bytes sent with their length
status: done
summary: What an agent, a script or the device tree sends to a UART goes out as it is, without its length behind it.
code:
  - crates/domain/sw_tree/src/value.rs
  - crates/faces/sw_mcp/src/streams.rs
  - crates/domain/sw_script/src/api/convert.rs
  - crates/ui/sw_tree_ui/src/property.rs
tests:
  - crates/domain/sw_tree/tests/it/model.rs
  - crates/faces/sw_mcp/tests/it/streams.rs
  - crates/tests/sw_commands_tests/tests/it/uart.rs
  - crates/ui/sw_tree_ui/tests/it/requests.rs
related: [AI-11, AI-44, AI-48, SCR-1]
agents:
  inside: a fault of sending
---

- It was: `send` of `68656c6c6f0a` to `devices.pw0.uart[1].tx` put `hello`, a line feed and `06` on the line. The UART panel
  was right: it sends its bytes as they are.
- Cause: a sink of bytes takes them alone (`TailBytes`), as `DynSink` in `wire_weaver_client` sends them. The three senders wrote
  them as a value of the sink's type, which has its length behind it.
- `sw_tree::value::encode_item` makes the bytes of an item for all three. A write to a property keeps the length.
- The question to the person shows the bytes as hex text, the same bytes that go out.
