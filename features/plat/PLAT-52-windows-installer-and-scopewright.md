---
id: PLAT-52
title: Windows installer and `scopewright self`
status: wip
summary: "`Scopewright-VERSION-setup.exe`, built with Inno Setup 7 in the release workflow's Windows job, installs Scopewright on Windows per user."
code:
  - deploy/scopewright.iss
  - deploy/scopewright.svg
  - crates/product/scopewright/src/install.rs
  - crates/product/scopewright/src/cli.rs
  - .github/workflows/release.yml
tests:
  - crates/product/scopewright/tests/it/install.rs
  - crates/product/sw_launch/tests/it/installer.rs
related: [PLAT-46]
agents:
  area: project
  can: Install the app from an unpacked release, list its kept releases, switch between them, or uninstall it.
  reach: [scopewright self install, scopewright self releases, scopewright self switch, scopewright self uninstall]
  lacks: On Windows the system's own settings uninstall it.
  words: [installer, setup, version]
---

Per user, no administrator: the launcher as `Scopewright.exe` in `%LOCALAPPDATA%\Programs\Scopewright`, a Start menu
entry, a desktop icon (a task, off by default), the folder on the user's PATH (a task, on), an uninstall entry in HKCU.
The entries and the window share the AppUserModelID `VHRD.Scopewright`, so the taskbar groups the window under the
entry. The `.ico` comes from `deploy/scopewright.svg` (`just icon`).

- `scopewright self install [--local]` keeps the release folder it runs from under `releases/<ID>/` and makes it
  current in `state.toml` (vhrd_egui's `ve_release`): a published release counts as good at once, a `--local` one
  is `VERSION-COMMIT-localN` on trial. `self releases` lists the kept releases, `self switch ID` changes the current
  one. On Linux the install is `~/.local/lib/scopewright` and also places the launcher, desktop entry and icon; on
  Windows the installer runs `self install --root {app}` from its payload.
- `scopewright --self-check` says which build runs and, started by the launcher, which release of which install,
  and checks that the release holds its program and launcher. It changes nothing.
- The uninstaller removes the install folder, the entries and the PATH entry; projects in
  `%USERPROFILE%\Scopewright` (PLAT-46) stay.
- Code: `deploy/scopewright.iss`, `crates/product/scopewright/src/install.rs`, `src/cli.rs`; the smoke job in
  `release.yml`. Tests: `install.rs` unit tests, `tests/it/install.rs` (Linux, the real binary),
  `crates/product/sw_launch/tests/it/installer.rs` (the smoke test: silent install, self-check, an update to a local
  release, a switch back, an uninstall that leaves no file).
- Missing: a person checks the installer once on a Windows PC by hand. An uninstall while the app runs leaves its
  locked release folder behind. An update by the app does not change the uninstall entry's version yet (W9).
