---
id: DEC-6
title: Decoders as scripts
status: wip
summary: A decoder written in Rhai, for trying out a protocol, attaches to tracks like a Rust one and shows its decode rate.
code:
  - crates/domain/sw_script_rhai/src/decode.rs
tests:
  - crates/domain/sw_script_rhai/tests/it/decoders.rs
related: [DEC-1, DEC-4, SCR-1, SCR-4]
---

It keeps the contract of the Rust decoders (`sw_decode_api`): items in, items out, gaps and an end.

- It runs on a thread of its own. Falling behind never holds the capture or the window.
- Its rate is shown against the rate of its input, with how far it is behind, so a script that is too slow is seen.
- It has no commands. Attached, it goes on as its input grows; after opening someone else's project it waits for a
  first Run.
- For speed a decoder is written in Rust or as a wasm module (DEC-4).

Works: a decoder kind made at run time, over a recording, in the decoder host. Missing: attaching one by name, its rate,
and the wait for a first Run.
