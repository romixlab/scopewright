---
id: DEC-1
title: Decoder host
status: wip
summary: A decoder reads tracks and writes tracks; it runs in the app or in a worker process, over recordings and live.
code:
  - crates/contracts/sw_decode_api/src
  - crates/domain/sw_decode/src
  - crates/domain/sw_link/src
  - crates/domain/sw_commands/src/decoders.rs
  - crates/domain/sw_commands/src/session/sources.rs
  - crates/domain/sw_commands/src/session/sources
  - crates/ui/sw_decode_ui/src
  - crates/product/scopewright/src/decoders.rs
  - crates/product/sw_worker/src
tests:
  - crates/domain/sw_decode/tests/it/main.rs
  - crates/domain/sw_decode/tests/it/stopped.rs
  - crates/domain/sw_link/tests/it/main.rs
  - crates/domain/sw_link/tests/it/worker.rs
  - crates/tests/sw_commands_tests/tests/it/decoders.rs
  - crates/product/sw_worker/tests/it/main.rs
  - crates/ui/sw_decode_ui/tests/it/decoders.rs
---
