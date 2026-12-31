---
id: PLAT-43
title: Windows build
status: done
summary: Scopewright builds and runs on Windows 11 x86_64 with the MSVC toolchain, and `just install` has a Windows variant.
code:
  - Cargo.lock
tests:
  - crates/product/scopewright/tests/it/open.rs
agents:
  inside: how the app is built on Windows
---

Scopewright builds and runs on Windows 11 x86_64 with the MSVC toolchain; [BUILDING.md](../../BUILDING.md) lists the tools and
steps, and `just install` has a Windows variant (`justfile`).

- Done: a build in a new Cargo home, as on a new PC, finds wire_weaver's checkout: `Cargo.lock` names its release
  commit, not the tag object (wire_weaver API-82).
- Done: the recipes run in Git for Windows' bash (`set windows-shell`); the 3D mouse's shared state is unix-only
  (`puck.rs`), so a Windows build has no warnings.
- Done: the headless UI tests that open a WAV pass on Windows (`tests/it/open.rs`), and `scopewright mcp` opens
  one in the running app over a named pipe.
