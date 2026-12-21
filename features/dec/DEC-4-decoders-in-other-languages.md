---
id: DEC-4
title: Decoders in other languages
status: planned
later: true
summary: A decoder written in another language runs as a wasm component in a sandbox, or as a worker process speaking `sw_decode_api` over wire_weaver.
---

Built-in Rust decoders keep calling the typed API directly in process, so neither route slows them.
