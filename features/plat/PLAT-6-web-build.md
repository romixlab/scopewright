---
id: PLAT-6
title: Web build
status: planned
summary: A subset of the native app for wasm32, as one bundle with both wgpu backends.
code:
  - crates.toml
  - crates/domain/sw_commands/src/clock_web.rs
  - crates/domain/sw_commands/src/tasks.rs
  - crates/product/scopewright/src/session.rs
---

Native-only functions show as disabled there. WebGPU where the page offers it, WebGL2 elsewhere;
`?renderer=webgpu|webgl` and a setting force one, as rerun's web viewer does.

- Published per device API version. Every crate but the native binary, the worker and test support compiles for
  wasm32 (`crates.toml`).
- `SystemClock` and `Threads` of `sw_commands` run on the page's clock, timers and event loop there.
- Left before `scopewright` compiles for wasm32: `sw_devices`, `wire_weaver` and `ww_si` as dependencies there too
  (`crates/product/scopewright/Cargo.toml`).
