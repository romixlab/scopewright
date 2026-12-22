---
id: DEC-1
title: Decoder host
status: planned
summary: A decoder reads tracks and writes tracks; it runs in the app or in a worker process.
code:
  - crates/contracts/sw_decode_api/src
  - crates/domain/sw_decode/src
  - crates/domain/sw_commands/src/decoders.rs
  - crates/ui/sw_decode_ui/src
  - crates/product/scopewright/src/decoders.rs
tests:
  - crates/ui/sw_decode_ui/tests/it/decoders.rs
---
