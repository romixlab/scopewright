---
id: PLAT-6
title: Web build
status: wip
summary: A subset of the native app for wasm32, as one bundle with both wgpu backends.
code:
  - crates/product/sw_web
  - crates/product/sw_web_cli
  - crates/tests/sw_web_testkit
  - crates/domain/sw_session_host/src/clock_web.rs
  - crates/commands/sw_commands/src/page_files.rs
  - crates/domain/sw_devices/src/page.rs
  - crates/product/scopewright/src/app/paged.rs
  - crates/product/scopewright/src/drawing.rs
  - crates/product/scopewright/src/reach.rs
  - crates/ui/sw_session_ui/src/saves.rs
  - crates/ui/sw_session_ui/src/projects/name.rs
  - crates/ui/sw_devices_ui/src/first.rs
  - crates/product/sw_web/src/page.rs
agents:
  area: project
  can: Run as a page in a browser, to look at a project or work with one device over the network.
  reach: [window]
  lacks: The page has no agents, scripts, USB devices or sound cards.
  words: [web, wasm, browser]
---

[docs/web.md](../../docs/web.md) says how to build, serve and load it.

- WebGPU where the page offers it, WebGL2 elsewhere; `?renderer=webgpu|webgl` and a setting say which comes first. A device's
  page is plain http, where browsers offer WebGL2 alone. A backend that does not start leaves the other, and a toast says
  why. The bottom bar names the one in use; a click there opens the Drawing settings. Each start has a canvas of its own, as
  a canvas keeps the first interface it gave. Where neither starts, the page names the reason for each and the browsers that work.
- The page connects to the device that served it, or to `?device=ws://...`. The device is taken from what it answers:
  the generic view (DEV-5) opens with one dedicated panel of each kind its API has, one with live values in front.
- No hub stands between the page and its device, so the page's own connection steers the device's clock onto UTC. The
  device's `clock.time_map` then has points to record. Native direct connections (DEV-8) steer too.
- A device accepts the app from its own page and from the app's https site. So the start page on a device's own page
  offers no other device, only that one; from the site any device with an address can be reached.
- The tab shows the app's icon and name, on a device's page followed by the page's own title (`sw_web/src/tab.rs`).
- A device that does not open is told whole on the Devices page (`sw_devices_ui::show_problem`). The message in the bottom bar
  turns neutral once the device is connected there.
- A device leaves the traits of shared crates out of its API's description. The app finds them in the snapshots it
  embeds, all of ww_stdlib: a page has no cache on disk and fetches none. A device that describes no API is a warning.
- The bundle is built as a `cdylib` alone. Cargo turns LTO off for a crate built as a library too, and without LTO the
  linker drops the registrations of the panels.
- The start page lies at `/run/`; the address `/` belongs to the website. Released Portwright firmware sends Chromium to
  `/?device=...`, so the root leads such a visit on to `/run/` with its query. `sw-web serve` leads every visit of `/` there.
- A project opens from a file the person picks, or with `?project=` from the page's own server. `#scopewright:place?…` shows a
  place in it (PLAT-86). The session lives in the page's memory.
- Where the browser has file pickers (Chromium, on https or localhost), Save as writes the file chosen in its dialog, and
  Save writes that file, or the one opened, again. The page holds the file's handle (`sw_web/src/pickers.rs`); the domain
  knows only that there is a file. A file opened twice goes to the session that has it (`isSameEntry`), and another
  session's Save as over it is refused.
- Elsewhere Save as asks for the file name in a window of the app, and each save is a download.
- An agent's save as is always a download, and opens no dialog. Next to a file the page writes it is a copy.
- The stores have no writer thread there: the app writes what is queued once per frame, within `STORE_WRITES_MAX`.
- A sound file goes on the timeline from the window of a data file; the page reads it in turns with its window (FILE-23).
- Functions that need the OS show as disabled with the reason: sound cards, local programs, agents, scripts, USB.
- `just web` makes `target/web` with a manifest; `sw_web_cli` holds the app to `BROTLI_MAX`. `just test-web` opens it
  in headless Chromium and Firefox, once from a stand-in of a dongle's page with that page's exact policy.
- Size on 24 Dec 2026: 61.2 MB raw, 19.1 MB gzip, 9.5 MB brotli; the limit is 32 MiB of brotli. On 23 Dec it was 8.1 MB,
  of which the code was about 5.7 MB, spread over many crates, and fonts and tables 1.9 MB.
- wire_weaver's API bundles are 25 MB raw and 0.5 MB brotli: each repeats the documentation of the types it shares with
  others.
- Two builds of one commit in different folders of one PC give the same files, by SHA-256.
- Frame time of the demo on 24 Dec 2026, drawn on the CPU of build-1 without a graphics card, median and 95 %: WebGL2 in
  Chromium 18.1 and 34.2 ms, in Firefox 7.0 and 11.0 ms; WebGPU in Chromium 7.2 and 12.2 ms. A graphics card is not measured.
- `wasm-opt -Oz` is not used: it makes the raw file 10 % smaller and the brotli file 8 % larger.
- An `https` page reaches a device at `ws://` on the local network in Chromium 159 once the person allows local network
  access. Without that permission the connection closes, and the app says what to allow.
- The release workflow builds the bundle beside the packages, attests it and puts it on the draft as
  `scopewright-VERSION-web.tar.gz`. `just release-sign` uploads it after the release is published, `just web-publish VERSION`
  later or to go back (vhrd_egui CHR-70). Both take only the build of the
  commit that the signed manifest names. Only the owner's upload key can write to the site; no workflow can.
- Each file of `app/VERSION/` has `.br` and `.gz` files beside it where they are smaller. Start pages have none, so each
  moves with one rename. The manifest names the locked `portwright_api`; `/ui/portwright-X.Y/` needs it at X.Y or newer.
- Left: the first upload to the site; the demo's pretend dongle, project files dropped on the page.
