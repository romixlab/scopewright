---
id: PLAT-6
title: Web build
status: wip
summary: A subset of the native app for wasm32, as one bundle with both wgpu backends.
code:
  - crates/product/sw_web
  - crates/product/sw_web_cli
  - crates/tests/sw_web_tests
  - crates/domain/sw_commands/src/clock_web.rs
  - crates/domain/sw_commands/src/page_files.rs
  - crates/domain/sw_devices/src/page.rs
---

[docs/web.md](../../docs/web.md) says how to build, serve and load it.

- WebGPU where the page offers it, WebGL2 elsewhere; `?renderer=webgpu|webgl` and a setting force one. A device's page is plain
  http, where browsers offer WebGL2 alone.
- The page connects to the device that served it, or to `?device=ws://...`. The device is taken from what it answers:
  a dedicated panel where the app has one, else the generic view (DEV-5).
- A project opens from a file the person picks and saves as a download. The session lives in the page's memory.
- The stores have no writer thread there: the app writes what is queued once per frame, within `STORE_WRITES_MAX`.
- Functions that need the OS show as disabled with the reason: sound cards, local programs, agents, scripts, USB.
- `just web` makes `target/web` with a manifest; `sw_web_cli` holds the app to `BROTLI_MAX`. `just test-web` opens it
  in headless Chromium and Firefox, once from a stand-in of a dongle's page with that page's exact policy.
- Left: the demo's pretend dongle, project files dropped on the page.
