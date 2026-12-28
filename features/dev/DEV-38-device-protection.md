---
id: DEV-38
title: What a device does without the app
status: done
summary: The card shows what a device did last to protect itself, its open holds, and lets a person set hold times.
code:
  - crates/domain/sw_devices/src/protection.rs
  - crates/domain/sw_devices/src/lifecycle.rs
  - crates/domain/sw_commands/src/level_choice.rs
  - crates/ui/sw_devices_ui/src/guard.rs
  - crates/ui/sw_device_panels/src/question.rs
  - crates/contracts/sw_api/guide/devices.md
tests:
  - crates/tests/sw_commands_tests/tests/it/held_levels.rs
  - crates/tests/sw_fake_device/src/bench.rs
  - crates/ui/sw_devices_ui/tests/it/guard.rs
related: [DEV-1, DEV-34, SCR-10, AI-3]
---

- The mark of a connected device comes from its API: `can protect itself`, `partly protected`,
  `no protection declared`, or `protection unknown` for firmware older than the declarations (format 0.18 of the API's model). A device that drives
  nothing has no mark. The tooltip names the outputs without a declaration.
- A device that serves `ww_lifecycle::LifecycleInfo` tells its last action, also one from before the app started. The
  device counts how long ago it was. The open holds and the choices are optional groups: the card shows what there is.
- A choice is a call of the device's own `set_level`, in the app as for an agent. The app adds no default and no limit:
  the device has its own time for each level, and says why it refuses one.
- `set_level` declares `unprotect`. A choice that stops the level counts as `persist` and follows the grants. A level
  that keeps going stays `unprotect`: the built-in policy refuses it to an agent, and the card asks the person.
- A script is refused `set_level` whole, since its rights come from the declared effects before any argument is known.
- `reset_levels` is the way out of choices the device cannot read. It keeps its declared effects.
