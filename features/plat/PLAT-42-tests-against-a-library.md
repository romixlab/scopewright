---
id: PLAT-42
title: Tests against a library commit
status: done
summary: "`just test-against LIB REV` runs the full tests with LIB moved to REV in Cargo.lock."
agents:
  inside: how the app is tested against a library
---

LIB is eventfull, vhrd_egui, wire_weaver, or any crate of a git dependency. Crates named after REV move the git
dependencies LIB shares to their newest commit. Cargo moves only the part LIB uses, and nextest refuses a repo at two
commits. A library runs it in a check checkout before its release tag (`justfile`).
