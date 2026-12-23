---
id: DEC-4
title: Decoders in other languages
status: planned
later: true
summary: A decoder written in another language runs as a wasm component in a sandbox, or as a worker process speaking `sw_decode_api` over wire_weaver.
related: [DEC-6]
---

Built-in Rust decoders keep calling the typed API directly in process, so neither route slows them. This is the way for
speed; a Rhai script (DEC-6) is the way to try a protocol out.
