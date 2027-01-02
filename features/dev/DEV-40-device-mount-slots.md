---
id: DEV-40
title: Mount slots of a device
status: testing
summary: An API the device loads in a mount slot shows under its slot and is used as the device's own.
code:
  - crates/domain/sw_tree/src/slots.rs
  - crates/domain/sw_tree/src/device.rs
  - crates/domain/sw_devices/src/slots.rs
  - crates/domain/sw_session_host/src/mounts.rs
  - crates/domain/sw_recording/src/sources/modules.rs
  - crates/domain/sw_recording/src/streaming.rs
  - crates/domain/sw_recording/src/record/reopen.rs
  - crates/domain/sw_device_capture/src/device.rs
  - crates/commands/sw_commands/src/acting.rs
  - crates/commands/sw_commands/src/gate.rs
  - crates/domain/sw_script/src/api/mod.rs
  - crates/faces/sw_mcp/src/catalogue.rs
  - crates/ui/sw_tree_ui/src/slot.rs
  - crates/ui/sw_tree_ui/src/panel.rs
tests:
  - crates/domain/sw_tree/tests/it/slots.rs
  - crates/domain/sw_devices/tests/it/slots.rs
  - crates/tests/sw_commands_tests/tests/it/slots.rs
  - crates/tests/sw_commands_tests/tests/it/slot_sources.rs
  - crates/domain/sw_script_rhai/tests/it/effects.rs
  - crates/faces/sw_mcp/tests/it/slots.rs
  - crates/ui/sw_tree_ui/tests/it/slots.rs
agents:
  area: devices
  can: Use and record an API that a device loads at run time, such as a firmware module, as its own.
  reach: [hub.connect, session.sources.list, capture.record]
  lacks: A slot inside a loaded module is not reached.
  words: [mount, plugin, extension]
---

A device can load an API at run time, such as a module of its firmware, in a mount slot of its own API: `mount!(hub)` is
one slot, `mounts!(ext)` an array of slots with names.

- **By path.** The session serves each slot beside its device as `devices.<role>.<slot>`: `devices.box0.hub.play`,
  `devices.box0.ext.left.gain`. Commands, scripts and agents use it as the device's own API, and the policy and the grants
  of the device's role hold for it.
- **In the view.** Under its slot stands "empty", or the crate and version of what is loaded and its tree, with the
  controls, watches, effects and questions of the device's own (`sw_tree_ui/src/slot.rs`).
- **A module that goes** ends its calls, streams and questions with the reason. Its tree stays with the controls off. The
  same one back finds its edits as they were.
- **Another module or version** starts anew: the view forgets every edit, watch and question of the old one. The rest of
  the view keeps its folds, edits and streams.
- **Nothing meant for one module goes to the next.** The view, the gate and a running script each compare the API in the
  slot (crate, version, hash) with the one the request was made for, right before they send it. A call or a write to a
  slot that finds no leave of the gate for the API there now is refused. The request also names its API, by a tag of the
  hash, and the slot refuses it when another API is there (`sw_devices/src/slots.rs`).

- **Its streams are sources of the device**, named by the slot and the path in the module: `box0 hub.beats`. They are
  recorded, plotted and read as the device's own (`sw_recording/src/sources/modules.rs`). A track names the module and its
  version. The same module back in its slot, or its device back, goes on on its track. Another module or version ends the
  recording with that reason and has tracks of its own.

Limits, as what a device tells is not trusted (`sw_tree/src/slots.rs`):

- 16 slots of a device, 31 bytes of a slot's name below the device, 8 levels deep, 1,024 levels.
- "Slots not reached" in the view names up to 16 slots left out, each with the reason, and counts the rest.
- The modules of a device list at most 64 streams, each with a path of at most 128 bytes. What is left out is counted
  among the missing sources.
- A view watches at most 16 streams, those of its slots included.

What stays open:

- A device whose WireWeaver does not count what is loaded in its slots gets no name of the API with a request. A value
  written to it right around a swap may still land in the new module.
- A slot inside a loaded module is shown with why it is not reached: WireWeaver's permission check ends there.
- A slot inside an element of an array has no name of its own and is not reached.
- The names of an array of slots are read when the device connects: a new slot shows after a reconnect.
- The lines of a port inside a module are not drawn from its line settings, as those of the device's own ports are.
- Dedicated views and the levels a script holds are for the device's own API alone.
