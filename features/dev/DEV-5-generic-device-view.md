---
id: DEV-5
title: Generic device view
status: done
summary: The API tree from introspection; call any method, read and write any property, watch any stream.
code:
  - crates/ui/sw_devices_ui/src/list.rs
  - crates/ui/sw_tree_ui/src/widget.rs
  - crates/ui/sw_tree_ui/src
  - crates/ui/sw_tree_ui/src/level.rs
  - crates/ui/sw_tree_ui/src/label.rs
  - crates/ui/sw_tree_ui/src/method.rs
  - crates/ui/sw_tree_ui/src/editor.rs
  - crates/ui/sw_tree_ui/src/property.rs
  - crates/ui/sw_tree_ui/src/stream.rs
  - crates/ui/sw_tree_ui/src/watching.rs
  - crates/domain/sw_tree/src/hole.rs
  - crates/ui/sw_tree_ui/src/outcome.rs
  - crates/ui/sw_tree_ui/src/panel/renewal.rs
  - crates/domain/sw_tree/src/device.rs
tests:
  - crates/ui/sw_tree_ui/tests/it/requests.rs
  - crates/tests/sw_commands_tests/tests/it/tags.rs
agents:
  area: devices
  can: Call any method, read or write any property and watch any stream by the device's own commands.
  reach: [hub.connect, layouts.open_widget#device-api]
  words: [API, register, generic, tree]
---

- Open API on a device's card opens it as a tab of kind `device-api` through `layouts.open_widget`
  (`sw_devices_ui/src/list.rs`, `sw_tree_ui/src/widget.rs`).
- The model and every request by role through the gate (`sw_tree`). The drawing is split by concern in
  `sw_tree_ui/src`. The tree, its arrays stacked or unrolled: `level.rs`, `label.rs`. Call forms: `method.rs`,
  `editor.rs`. Reads and writes: `property.rs`. Watches and sinks: `stream.rs`, `watching.rs`. Effects:
  `effects.rs`. Answers as Rust expressions or debug: `outcome.rs`.
- A trait that a `_ui` crate shows on its own offers its dedicated view, for one element, all of an array or every
  place at once (`dedicated.rs`).
- A part whose trait the device names without its definition, and that no embedded snapshot defines, is a hole
  (`sw_tree/src/hole.rs`). It closes only its own branch: the view, the sources and the agents' paths name the part, its
  trait and what helps, and serve the rest.
- Every request names the API it was built for, by a tag of the API's hash. Once another device or other firmware is there,
  the session refuses it before the gate asks and before the device sees it. The view then says so and reads the API anew.
  It never repeats a write or a call by itself. An API without a hash has no tag and is served as it is.
