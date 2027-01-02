---
id: DEC-1
title: Decoder host
status: wip
summary: A decoder reads tracks and writes tracks; it runs in the app or in a worker process, over recordings and live.
code:
  - crates/contracts/sw_decode_api/src
  - crates/domain/sw_decode/src
  - crates/domain/sw_link/src
  - crates/commands/sw_library/src/decoders.rs
  - crates/commands/sw_commands/src/session/sources.rs
  - crates/domain/sw_attach/src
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
  - crates/domain/sw_decode/tests/it/rate.rs
agents:
  area: analyse
  can: Attach a decoder to sources, which decodes recordings and follows live ones.
  reach: [library.decoders, session.sources.attach_decoder, session.sources.detach_decoder]
  words: [protocol, parse]
---
- An item that came late to an input is decoded in its place where the decoder is not past it, and told as lost where it is. A
  recording decoded again after it ended has every one in its place. The pace of a decoder counts them too.
