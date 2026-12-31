---
id: PLAT-51
title: Linux install
status: done
summary: "`curl -sSfL https://github.com/romixlab/scopewright/releases/latest/download/install.sh | sh` installs into the home folder, no root (`deploy/install.sh`)."
code:
  - deploy/install.sh
  - crates/product/scopewright/src/install.rs
tests:
  - crates/product/scopewright/tests/it/install.rs
related: [PLAT-52]
agents:
  inside: how the app gets onto a Linux PC, told by PLAT-52
---

The release workflow stamps its version into the script, which fetches that release's package. The script picks the
package by `uname -m`, checks it against its `.sha256` (refused without `sha256sum`), unpacks it into a temporary
folder, stops on a missing shared library, and runs `scopewright self install` (PLAT-52) from there.

- The release workflow attaches `install.sh` to every release, after it installed the x86_64 package in clean
  Ubuntu 24.04 and Arch containers, ran `--self-check` and `--version` through the launcher, found the menu entry
  and icon, and uninstalled.
- `scopewright self uninstall` removes the launcher, menu entry, icon and every kept release; settings, logs and
  projects stay (`crates/product/scopewright/src/install.rs`, test in `tests/it/install.rs`).
