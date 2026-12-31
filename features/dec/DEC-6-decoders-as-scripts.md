---
id: DEC-6
title: Decoders as scripts
status: wip
summary: A decoder written in Rhai, for trying out a protocol, attaches to tracks like a Rust one and shows its decode rate.
code:
  - crates/domain/sw_script_rhai/src/decode.rs
  - crates/domain/sw_decode/src/rate.rs
  - crates/domain/sw_decode/src/scripted.rs
  - crates/domain/sw_attach/src/scripted.rs
  - crates/domain/sw_attach/src/decoding/changed.rs
  - crates/ui/sw_decode_ui/src/rate.rs
tests:
  - crates/domain/sw_script_rhai/tests/it/decoders.rs
  - crates/tests/sw_commands_tests/tests/it/script_decoders.rs
related: [DEC-1, DEC-4, DEC-12, SCR-1, SCR-4]
agents:
  area: scripts
  can: Write a decoder for a protocol of your own as a script and attach it to tracks.
  reach: [scripts.create, session.sources.attach_decoder, session.sources.decoder_rate]
  words: [custom protocol, Rhai]
---

It keeps the contract of the Rust decoders (`sw_decode_api`): items in, items out, gaps and an end.

- It runs on a thread of its own. Falling behind never holds the capture or the window.
- Its rate is shown against the rate of its input, with how far it is behind, so a script that is too slow is seen.
- It has no commands. Attached, it goes on as its input grows; after opening someone else's project it waits for a
  first Run.
- For speed a decoder is written in Rust or as a wasm module (DEC-4).

- The Decoders panel shows the rate of every decoder, a Rust one too.
- When its text changes it decodes again from the start; a text that does not compile leaves the old items.

- A project keeps it attached (DEC-12). One of another person stands as off until its first Run.

Missing: a lane does not show a decoder's rate or error.
