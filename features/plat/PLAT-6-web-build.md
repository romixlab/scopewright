---
id: PLAT-6
title: Web build
status: planned
summary: A subset of the native app for wasm32, as one bundle with both wgpu backends.
code:
  - crates.toml
  - crates/product/scopewright/src/session.rs
---

Native-only functions show as disabled there. WebGPU where the page offers it, WebGL2 elsewhere;
`?renderer=webgpu|webgl` and a setting force one, as rerun's web viewer does.

- Published per device API version. Every crate but the native binary, the worker and test support compiles for
  wasm32 (`crates.toml`).
- Left before `scopewright` compiles for wasm32: a browser clock and task runner in place of `SystemClock` and
  `Threads`, and `sw_devices` as a dependency there too (`crates/product/scopewright/src/session.rs`).
