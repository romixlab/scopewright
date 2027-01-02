---
id: DEV-34
title: Every panel asks before dangerous calls
status: done
summary: A person's destructive, permanent or reset call asks first in every device panel; a setting acts at once.
code:
  - crates/ui/sw_device_panels/src/question.rs
  - crates/ui/sw_device_panels/src/device.rs
  - crates/commands/sw_commands/src/asking.rs
tests:
  - crates/ui/sw_portwright_ui/tests/it/asking.rs
  - crates/tests/sw_commands_tests/tests/it/asking.rs
related: [DEV-27]
agents:
  inside: what a device panel asks the person before a dangerous call
---

The question shows at the foot of the panel. It names the call and says what is lost, what restarts or what the device
keeps. All that the call sends can be read, long arguments under a fold; one that cannot be shown whole can only be
cancelled. Cancel is the default (Enter, Escape). The question goes when the device or the panel goes.

- The gate's policy decides what asks (AI-3), as in DEV-27. A panel leaves out a call that only persist would ask about:
  its control says what it sets and can be moved back. So a name, a setting and a slider act at once.
- Destructive, permanent and reset ask, also together with persist: `settings.reset`, `meter.reset_totals`,
  `hub.recover`, `boot.reboot`.
- The device view and agents are asked about persist as before.
- Each device panel calls on an asking caller of its own. Past `ASKING_MAX` open ones a panel's calls run at once, and
  its foot says so.
- Every panel of `role_panel!` has it; no panel builds a question of its own.
- The palette and shortcuts still run these calls without asking.
