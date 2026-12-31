---
id: PLAT-41
title: Contracts numbered per release
status: done
summary: A contract crate keeps its working schema in `schema/unreleased.json`, without a version; sessions write it.
tests:
  - crates/contracts/sw_api/tests/it/release.rs
  - crates/contracts/sw_api/tests/it/schema.rs
agents:
  inside: how releases of the app number its contracts
---

`just release-files`, which `perch release` runs after its bump, numbers each changed one: `VERSION` + 1 and
`schema/v{N}.json`. Unchanged, `VERSION` stays. It also saves the API snapshots.

- Done: `sw_api/tests/it/release.rs` (`release_files`, run with `SW_RELEASE_FILES=1`; scratch-release tests); the
  schema test writes `unreleased.json` (`schema.rs`).
