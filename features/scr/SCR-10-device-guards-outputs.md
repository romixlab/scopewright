---
id: SCR-10
title: The device guards the outputs of a script
status: done
summary: The app holds the levels a script writes, so the device sets the script's safe values itself when the app dies.
code:
  - crates/domain/sw_script/src/guard.rs
  - crates/domain/sw_script/src/guarding.rs
  - crates/domain/sw_script/src/run_guard.rs
  - crates/domain/sw_devices/src/ww_hub/hold.rs
  - crates/domain/sw_commands/src/script_guards.rs
  - crates/ui/sw_script_ui/src/tile.rs
tests:
  - crates/product/scopewright/tests/it/script_hold.rs
  - crates/domain/sw_script/src/guard.rs
  - crates/domain/sw_script_rhai/tests/it/safe.rs
related: [SCR-9, SCR-1, AI-1, AI-3]
---

A script that declares safe values (SCR-9) asks for their protection. Before it writes below a level its device lets a
program hold, such as one channel of a supply, the app takes that level and hands over the safe value of the write. The
app then gives signs of life, also while the script is paused or waits. When they stop, the device sets the values.

- The innermost level above a property of `safe(..)` is held, and any level the device takes no writes on without a hold.
- The device names the time from the last sign of life. The app chooses none.
- The values go over with the last written first, the order in which the device writes them. One somebody else set
  meanwhile is taken off the list.
- A level in use by another program, or a value the device refuses, stops the write it covers. The error names the
  property and the reason.
- Older firmware and levels without a hold change nothing: the script runs, and its output says once that nothing guards
  them.
- A hold that is lost ends the script with the reason. No value from before the run is put back there, and the level is
  free for the next run.
- At a normal end the app sets the safe values and ends the hold. What the device's API declares for that end comes last
  and wins; the output says where it differs from the script.
- Scripts on one level share its hold. The last of them ends it.
- "Unguard outputs" (`scripts.leave_unguarded`) lets the outputs go on without the app. Only a person may do it, and only
  where the device allows it. The app still sets the safe values at the end of the script.

This is not a safety system. The device decides what it guards, and one that guards nothing keeps what was set last.
