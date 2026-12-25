# Working on Scopewright

Guidance for AI agents and contributors. Read this before changing code.

Scopewright is a protocol analyzer and device bench for WireWeaver devices. It records I2C, UART, GPIO, power and
USB PD traffic, shows it on one timeline, decodes it, and sends commands back. The first scope is everything the
Portwright dongle supports. The app is at its start; see FEATURES.md.

## features/ is the source of truth

[features/](features) holds one file per feature, `features/<area>/<ID>-<slug>.md`; clips in `features/media/` go
through Git LFS. [FEATURES.md](FEATURES.md) is the index `spl features index` generates; never edit it by hand.

- Read the relevant area's files before starting.
- Name IDs with a short slug when talking to a person (`DEV-1 device-list`, never a bare `DEV-1`). Commit
  messages, CHANGELOG and code `TODO`s keep the bare ID.
- Update the feature's file in the same commit as the code: status, summary, paths. Then regenerate the index.
- A new feature or an unfixed bug gets the next free ID of its area (`DEV-2`, `I2C-1`). An obsolete one gets
  `status: dropped`, with `superseded_by` when another replaces it. Never renumber or reuse IDs.
- Status is tracked nowhere else. A code `TODO` references an ID: `// TODO(DEV-3): ...`.

## CHANGELOG.md records every change

Every change a user would notice gets an entry under `## [Unreleased]` in the same commit: `### Added`,
`### Changed`, `### Fixed`, `### Removed`. One line, at most 20 words, with the feature ID in parentheses. Pure
refactors and typo fixes need no entry.

## Layout

A Cargo workspace with a virtual root. Crates sit in `crates/<layer>/<crate>`, the folder named after the crate,
prefix `sw_` (the binary crate is `scopewright`). [crates.toml](crates.toml) is the crate map: the layers, and per
crate its layer, description, allowed dependencies and extra spirit_level tiers. `spl check` holds cargo's graph to
it.

[ARCHITECTURE.md](ARCHITECTURE.md) explains the layers and holds the generated crate table.

- Most crates are shells: the map reserves name, layer and edges, and `lib.rs` names each planned dependency with
  `use x as _;`. Fill the shell a feature belongs to instead of growing a neighbour.
- A new crate or a new edge goes into `crates.toml` first, then into the manifests. `spl check --fix` rewrites the
  crate table in ARCHITECTURE.md.
- A decoder never sees the domain or egui, so the same crate runs in the app and in `sw_worker`.
- The contracts, `sw_regmap` and every decoder are `no_std` (`core` and `alloc`) and build for wasm, so they also
  run in firmware and as sandboxed plugins. `spl check` builds them for `thumbv7em-none-eabihf` and wasm32.
- Crates that draw carry `tiers = ["ui", "egui"]` in the map; the others are not held to the UI lints.
- The native app is the product; the web build (PLAT-6) is a subset of it. Native code uses what serves it best:
  threads, rayon, tokio, files, processes. Never slow or simplify the native path for the web.
- Every crate but `scopewright`, `sw_worker`, the `faces` and the `tests` layer must compile for wasm32, nothing
  more. A part that needs the OS sits behind `cfg(not(target_arch = "wasm32"))`; on the web that function is absent
  and the UI shows it disabled with the reason. rayon's `par_iter` is fine everywhere: on wasm32 it runs on the calling thread.
- A `contract = true` crate exports `VERSION` and keeps `schema/v<VERSION>.json`. A session never raises them: it
  writes `schema/unreleased.json` (`UPDATE_SNAPSHOTS=1` on sw_api's schema test; sw_items' by hand); a release
  numbers it.
- Every action is a command of `sw_api` with its effect (AI-1). A panel, the palette and a shortcut call the
  command; they never change the domain directly, so an agent over MCP can do the same. Reads of track data may go
  to the domain crates.
- The session runs in the app's process, but its API must also work across a process boundary: remote workers, a
  served session. So commands take and return wire_weaver types only.
- A model crate comes before its `_ui` crate. What a CLI, a worker or a test needs never depends on egui.
- A wrong edge is fixed by moving the code, never by widening a layer's `allow`.
- A new crate has a README, a `description`, crate docs, `[lints] workspace = true`, `publish = false`, and takes
  every dependency from `[workspace.dependencies]` with `default-features = false`.
- The app shell, the timeline, the device hub and the bit views come from vhrd_egui, eventfull and wire_weaver by
  git (Cargo.lock pins the commit). Fix a problem in one of them there, not around it here.

## Commands

```sh
just test            # nextest (unit tests, headless UI tests), then the doctests
just test --changed  # only the crates changed against main and their dependents
just lint            # spl check: rustfmt, clippy and every spirit_level lint
just run
just snapshots       # refresh the UI image snapshots after an intended visual change
just install         # scopewright on PATH
```

Before declaring a change done: `just lint` and `just test` pass. After a change to what a window shows, refresh
the snapshot and look at the PNG.

## spirit_level

`spirit_level.toml` extends the `big`, `ai` and `egui` tiers and both units sets, and raises many lints from warn
to deny: the workspace started empty, so there is no backlog.

- `spl explain LINT` says why a lint exists and how to fix a finding.
- Fix the cause. Waive only where the code is right as it is: `// spirit-level: allow(LINT) reason`.
- Never lower a level or raise a limit to get green. The limits: a function 80 lines and complexity 10, a file 600
  lines, a crate 8,000 lines.
- Quantities, indices, counts and durations carry their unit in the type (`exact_units`), inside functions too.

## Code conventions

- An error of operation is a `Result` with a typed error that keeps its cause. No `unwrap` or `expect` on data
  from a device, a file or a person; the UI shows the error.
- Library code never prints and never panics on outside data. The binary prints in one place.
- Log with the macros of `logweaver_marks` (PLAT-15), never a call's arguments. A mark holds 128 bytes of arguments: clip
  paths and error texts. No span across an `.await`.
- Everything that grows from input has a named `_max` limit: queues, buffers, lists read from a device.
- No `unsafe`. No `todo!()`, commented-out code, or stop-gap comments; planned work is `TODO(ID)`.
- Channels are bounded. UI code never blocks: device I/O runs elsewhere and is polled per frame.
- Decoders and importers parse untrusted input: each has a fuzz target with its corpus in git.
- No bundled C and no `-sys` crate without a reason written here. Those in the graph today come with the
  windowing stack (winit, wgpu), on macOS alone with nusb (`io-kit-sys`, the bindings to IOKit for USB), on Linux
  with cpal (`alsa-sys`: the system's ALSA library for sound files; a build needs ALSA's development files), and
  with the update check's TLS (`ring`, rustls' crypto in C and assembly: no pure-Rust provider is production-ready).
  They are listed in `spirit_level.toml`.

## UI conventions

The rules of the vhrd_egui guide (`egui_app_skill/references/ui-guide.md` there):

- A tooltip on every control, number and abbreviation: what it is, its unit, what a click does.
- Related items highlight together on hover (`ve_basics::hover_link`).
- All options stay visible; one that cannot be used is disabled with a tooltip saying why.
- Nothing pops up over the work. Short notices are toasts.
- Colours, spacing and type come from `ve_theme` tokens; a status colour always has a text label.
- A list cut for room keeps the rest under a fold (`ve_basics::fold_rest`), never a bare "N more".
- State is one of three kinds: settings (saved), visual (saved), transient (rebuilt at start, never saved).

## Tests

- Pure logic has unit tests. Each crate's integration tests are one binary, `tests/it/main.rs`.
- UI behaviour has headless egui_kittest tests: the real app, widgets found by accessible label, clicks, typing,
  image snapshots. Never open a real window to test.
- An image snapshot is compared with `h.snapshot_options(name, &sw_ui_testkit::snapshot_options())`, one of the
  whole app with `crate::picture::picture`; never with `h.snapshot(name)`: x86 and aarch64 render differently.
- Device code is tested against a fake device from the `tests` layer; at least one test per contract drives the
  real implementation.
- A bug fix starts with a test that fails without the fix, in the same commit.

## Commits

Conventional Commits with a scope: `feat(devices): list devices from the hub (DEV-1)`. Imperative, lowercase after
the colon, at most 60 characters. The body says what and why in at most 5 lines and ends with a `Tested:` line.
One logical change per commit; a move is never edited in the same commit.

Three branches, named in repos.toml:

- `nightly`: finished work lands here at once. All of it compiles and the changed tests passed; no full run is waited for.
- `beta`: a point of `nightly` released as `X.Y.Z-beta.N`. The full tests run on it while people use it. A fix lands here
  first, then `beta` is merged back into `nightly`.
- `main`: stable. It moves by fast-forward to a beta whose full run is green and that proved itself.

Work happens on a branch off `nightly`.

## Versions

One version for the workspace. Work commits add CHANGELOG entries under `[Unreleased]` without a bump; a release
turns them into the next version's section. `--version` prints the version, the git SHA and the commit time.
`just release-files`, which `perch release` runs after its bump, writes the rest: each contract whose
`schema/unreleased.json` changed gets `VERSION` + 1 and `schema/v<N>.json`, and each crate of stored types its API
snapshot. A library (eventfull, vhrd_egui, wire_weaver) runs `just test-against LIB REV` here before its tag.

## Template upgrades

The `scopewright` crate started from the vhrd_egui app template; `crates/product/scopewright/ve_app.json` records
the version and answers. To upgrade, follow `egui_app_skill/references/upgrade.md` in vhrd_egui and compare by
meaning: this crate lives in a workspace and differs from the template's single-crate layout.
