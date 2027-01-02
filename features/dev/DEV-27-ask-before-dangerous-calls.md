---
id: DEV-27
title: Ask before dangerous calls
status: done
summary: In the view and the device panels, a person's destructive or permanent call, or one with an effect the app doesn't know, asks first.
code:
  - crates/domain/sw_actors/src/ruling.rs
  - crates/commands/sw_commands/src/asking.rs
  - crates/ui/sw_tree_ui/src/question.rs
  - crates/ui/sw_device_panels/src/own.rs
  - crates/tests/sw_ui_testkit/src/asked.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/asking.rs
  - crates/ui/sw_tree_ui/tests/it/questions.rs
  - crates/ui/sw_uart_ui/tests/it/questions.rs
  - crates/ui/sw_i2c_ui/tests/it/questions.rs
  - crates/ui/sw_audio_in_ui/tests/it/questions.rs
  - crates/ui/sw_devices_ui/tests/it/questions.rs
  - crates/ui/sw_timeline_ui/tests/it/asked.rs
  - crates/ui/sw_keep_rules_ui/tests/it/asked.rs
  - crates/product/scopewright/tests/it/asked.rs
related: [AI-3]
agents:
  inside: what the device view asks the person before a dangerous call
---

So do reset and persist, unless the header switch turns them off. The question shows under the item's row and names the
call, its arguments as Rust, and what may be lost. Cancel is the default (Enter, Escape). The question goes when the
device or the view goes.

- It uses the gate's policy (AI-3), with no second one. The default policy has a rule that asks the person about
  `PERSON_ASKED`; the switch edits that rule through `set_policy`.
- A person's call is held only on a caller that shows the question (`Commands::asking`, `sw_panels::Asking`). A
  read or a stream open never asks. Undeclared effects run for a person; agents are unchanged.
- The terminal, the I2C tile, the set-up of a sound card and the Devices list ask at their own place, also before a hub
  command that takes a device from another project's recording (`sw_device_panels::OwnQuestions`). Their calls follow the
  project that the window shows.
- The palette, the shortcuts, the menus, the pages and the timeline call no device. The dangerous commands they run are named
  by their own question or button; a test of each crate holds the list (`sw_ui_testkit::asked`).
- Code: `sw_actors/src/ruling.rs`, `policy.rs`; `sw_commands/src/asking.rs`; `sw_tree_ui/src/question.rs`.
- Tests: `sw_commands_tests/tests/it/asking.rs`, `sw_tree_ui/tests/it/questions.rs`.
