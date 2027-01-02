---
id: SCR-10
title: The device guards the outputs of a script
status: done
summary: The app arms the levels a script writes; the device sets its own safe values there when the app dies.
code:
  - crates/domain/sw_script/src/guard.rs
  - crates/domain/sw_script/src/guarding.rs
  - crates/domain/sw_script/src/run_guard.rs
  - crates/domain/sw_devices/src/ww_hub/arm.rs
  - crates/commands/sw_commands/src/script_guards.rs
  - crates/ui/sw_script_ui/src/tile.rs
tests:
  - crates/product/scopewright/tests/it/script_arm.rs
  - crates/domain/sw_script/src/guard.rs
  - crates/tests/sw_hub_testkit/src/supply.rs
  - crates/domain/sw_script_rhai/tests/it/safe.rs
related: [SCR-9, SCR-1, AI-1, AI-3]
agents:
  inside: what the device itself does for the outputs of a script when the app dies
---

A script that declares safe values (SCR-9) asks for their protection. Before it writes below a level its device lets a
program arm, such as one channel of a supply, the app arms that level through the device's `ww_arming::Arming`. It then
pings the device, also while the script is paused or waits.

Two things set an output safe, and they are not the same:

- **The app sets the script's own values** when the script ends, fails, hangs or is stopped, and disarms the level after
  that.
- **The device sets the values its own API declares** when the pings stop: the app or the PC died, or the line broke. It
  never gets the script's values. An output for which the API declares nothing stays as the script left it.

The details:

- Before the script does anything to a device, its output names each of its values that the device would not set by
  itself, and what the device sets there instead.
- The innermost level above a property of `safe(..)` is armed, and any level the device takes no writes on without a
  program.
- The device names the time it waits for a ping. The app chooses none.
- A value the property does not take is an error of the check, so nothing is switched on. A device has no way to say
  before the start that it would refuse a value for a reason of its own. The app then tells it at the end and
  disarms the level as lost, so that the device sets its own values.
- A level in use by another program stops the write it covers. The error names the level and the program.
- A level is told as not guarded, with the reason, where the firmware arms nothing (it has only the holds of before, or
  neither), where a person set it to keep going without a program, and where a declared value cannot be worked out.
  The script runs all the same.
- An arming that is lost ends the script with the reason: no ping in time, a person who disarmed it, a restart of the
  device. The app arms the level again only to set those values of the script that the device did not set. No value from
  before the run is put back there, and the level is free for the next run.
- What the device's API declares for a normal end comes last and wins; the output says where it differs from the script.
- Scripts on one level share its arming. The last of them ends it.
- "Unguard outputs" (`scripts.leave_unguarded`) lets the outputs go on without the app. Only a person may do it, and only
  where the device allows it. The app still sets the safe values at the end of the script.

This is not a safety system. The device decides what it guards, and one that guards nothing keeps what was set last.
