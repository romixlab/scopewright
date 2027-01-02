---
id: PLAT-77
title: Types the app knows
status: testing
summary: The inspector shows the definition of every type the app knows, also where the project's file has only its name.
code:
  - crates/contracts/sw_items/src/definitions.rs
  - crates/contracts/sw_items/src/item_crate.rs
  - crates/domain/sw_capture/src/carried.rs
  - crates/domain/sw_device_capture/src/device.rs
  - crates/commands/sw_commands/src/lib.rs
  - crates/domain/sw_reader/src/decoders.rs
  - crates/product/scopewright/src/session.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/can_logs.rs
  - crates/tests/sw_commands_tests/tests/it/defined.rs
  - crates/tests/sw_commands_tests/tests/it/device_fields.rs
  - crates/product/scopewright/src/session.rs
  - crates/product/scopewright/src/decoders.rs
related: [TL-345]
agents:
  inside: where the Inspector finds the definition of a type
---

- Every run the app begins carries the bundle of its item crate, `sw_items`, made from its source when the crate compiles
  (`ww_api::source_bundle!`), and its tracks and items name it by hash. An analysis' run carries its units' (eventfull
  AX-41).
- The run of a decoder carries the definitions of every crate its outputs name: an output port brings the crate's version,
  wire line and bundle with it (`sw_items::ItemCrate`). A file read onto a run brings those of its reader.
- A recording carries the API of each device it records, added when the device joins the run (eventfull CORE-221).
  Analyses read the fields of its items by it, live and in a project opened again without the device.
- The app embeds the API snapshots of the crates in `Cargo.lock` and of every crate of ww_stdlib
  (`ww_api::snapshot_set!`): `exact_units`, `ww_si`, `sw_items` and the rest. A new type is in by itself. Nothing is
  decoded before it is asked for.
- The file's own definition leads. The app's is taken where the file has none and the wire version reads it, or the
  crate version is the very same; else the page says both versions (eventfull TL-358).
- The page says "From this file." or "Known to Scopewright, not in this file.".
- `exact_units` declares no wire version, so its types are taken at the same crate version only.
