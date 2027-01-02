---
id: TL-9
title: Batched streams recorded
status: done
summary: Batched streams are recorded entry by entry, on wire_weaver's by-path reading of batches.
code:
  - crates/domain/sw_devices/src/streams.rs
  - crates/domain/sw_device_capture/src/batched.rs
  - crates/faces/sw_mcp/src/streams.rs
  - crates/ui/sw_tree_ui/src/stream.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/record.rs
agents:
  inside: how batched streams are recorded; TL-5 tells of recording
---

They rest on wire_weaver's by-path reading of batches (its CLT-89).

- Done: they are sources that can be recorded (`sw_devices/src/streams.rs`). A timed entry stands at its own
  device time, placed as a head time is; the track keeps its value alone, of the stream's item type
  (`sw_device_capture/src/batched.rs`, `record.rs`). Tests: `sw_commands_tests/tests/it/record.rs`, `sources.rs`.
- Done: `follow` over MCP and the Device API view's watch show each entry with its time
  (`sw_mcp/src/streams.rs`, `sw_tree_ui/src/stream.rs`).
