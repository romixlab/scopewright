---
id: DEV-38
title: What a device does without the app
status: done
summary: The card shows what a device did last to protect itself, which program has each level, and sets how long it waits for one.
code:
  - crates/domain/sw_devices/src/protection.rs
  - crates/domain/sw_devices/src/lifecycle.rs
  - crates/domain/sw_devices/src/levels.rs
  - crates/commands/sw_commands/src/level_choice.rs
  - crates/ui/sw_devices_ui/src/guard.rs
  - crates/ui/sw_device_panels/src/question.rs
  - crates/foundation/sw_guide/guide/devices.md
tests:
  - crates/tests/sw_commands_tests/tests/it/held_levels.rs
  - crates/domain/sw_devices/tests/it/armed.rs
  - crates/tests/sw_fake_device/src/bench.rs
  - crates/tests/sw_hub_testkit/src/armed.rs
  - crates/ui/sw_devices_ui/tests/it/armed.rs
  - crates/ui/sw_devices_ui/tests/it/guard.rs
related: [DEV-1, DEV-34, SCR-10, AI-3]
agents:
  area: devices
  can: Tell what a device did last to protect itself, and set how long it waits for a program.
  reach: [hub.connect]
  lacks: Only the person lets an output go on without a program.
  words: [watchdog, safe state, arming, ping, lifecycle]
---

- The mark of a connected device comes from its API: `can protect itself`, `partly protected`,
  `no protection declared`, or `protection unknown` for firmware older than the declarations (format 0.18 of the API's model). A device that drives
  nothing has no mark. The tooltip names the outputs without a declaration.
- A device that serves `ww_lifecycle::LifecycleInfo` tells its last action, also one from before the app started. The
  device counts how long ago it was. The open holds and the choices are optional groups: the card shows what there is.
- A program arms a level through the trait `ww_arming::Arming` mounted in it; on older firmware it holds the level
  through the protocol. The card finds both in the device's API and says "armed" of both. It shows whether a program is
  required, the ping time, who has the level and since when, how the last arming ended and how long ago, how many safe
  values failed, and under a fold the safe values with their events. A level told both ways shows once.
- No ping in time, a program that is lost and a person who disarmed it are three reasons. Firmware of `ww_lifecycle`
  w1.0 tells one word for all three and no time since when: the card then leaves the time out. A step that failed or
  took too long asks for a look, as a safe value that was not written does.
- The trait's `state` is optional. Where the firmware leaves it out, the card says that the device does not tell who has
  the level, and never that no program has it. A state or an end of newer firmware shows as not known.
- At most 64 armed levels of a device are followed, each changing at most ten times a second. The app only reads: it
  never arms, pings or disarms a level on its card, and the device never tells the id of an arming.
- A choice is a call of the device's own methods, in the app as for an agent: `set_time` and `stop_without_host`
  (`persist`) follow the grants. `keep_going_without_host` (`unprotect`) is refused to an agent by the built-in policy,
  and the card asks the person. The app adds no default and no limit: the device says why it refuses a time.
- Firmware from before these methods has `set_level` alone, which sets both parts and declares `unprotect`. Only there a
  choice that stops the level counts as `persist`, and the card sends the other part as it was read. A script is refused
  `set_level` whole, since its rights come from the declared effects before any argument is known.
- `reset_levels` is the way out of choices the device cannot read. It keeps its declared effects.
