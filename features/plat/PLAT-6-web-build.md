---
id: PLAT-6
title: Web build
status: wip
summary: A subset of the native app for wasm32, as one bundle with both wgpu backends.
code:
  - crates/product/sw_web
  - crates/product/sw_web_cli
  - crates/tests/sw_web_testkit
  - crates/domain/sw_commands/src/clock_web.rs
  - crates/domain/sw_commands/src/page_files.rs
  - crates/domain/sw_devices/src/page.rs
  - crates/product/scopewright/src/app/paged.rs
  - crates/product/scopewright/src/reach.rs
  - crates/ui/sw_devices_ui/src/first.rs
---

[docs/web.md](../../docs/web.md) says how to build, serve and load it.

- WebGPU where the page offers it, WebGL2 elsewhere; `?renderer=webgpu|webgl` and a setting force one. A device's page is plain
  http, where browsers offer WebGL2 alone.
- The page connects to the device that served it, or to `?device=ws://...`. The device is taken from what it answers:
  the generic view (DEV-5) opens with one dedicated panel of each kind its API has, one with live values in front.
- A device leaves the traits of shared crates out of its API's description. The app finds them in the snapshots it
  embeds, all of ww_stdlib: a page has no cache on disk and fetches none. A device that describes no API is a warning.
- The bundle is built as a `cdylib` alone. Cargo turns LTO off for a crate built as a library too, and without LTO the
  linker drops the registrations of the panels.
- A project opens from a file the person picks and saves as a download. The session lives in the page's memory.
- The stores have no writer thread there: the app writes what is queued once per frame, within `STORE_WRITES_MAX`.
- Functions that need the OS show as disabled with the reason: sound cards, local programs, agents, scripts, USB.
- `just web` makes `target/web` with a manifest; `sw_web_cli` holds the app to `BROTLI_MAX`. `just test-web` opens it
  in headless Chromium and Firefox, once from a stand-in of a dongle's page with that page's exact policy.
- Size on 23 Dec 2026: 62 MB raw, 17.5 MB gzip, 8.1 MB brotli. The code is about 5.7 MB of the brotli size, spread over
  many crates; fonts and tables are 1.9 MB. wire_weaver's API bundles are 25 MB raw and 0.5 MB brotli: each repeats the
  documentation of the types it shares with others.
- `wasm-opt -Oz` is not used: it makes the raw file 10 % smaller and the brotli file 8 % larger.
- An `https` page reaches a device at `ws://` on the local network in Chromium 159 once the person allows local network
  access. Without that permission the connection closes, and the app says what to allow.
- Left: the demo's pretend dongle, project files dropped on the page.
