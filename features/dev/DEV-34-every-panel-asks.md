---
id: DEV-34
title: Every panel asks before dangerous calls
status: done
summary: A person's destructive or permanent call asks first in every device panel, as in the device view.
code:
  - crates/ui/sw_panels/src/question.rs
  - crates/ui/sw_panels/src/device.rs
tests:
  - crates/ui/sw_portwright_ui/tests/it/asking.rs
related: [DEV-27]
---

The question shows at the foot of the panel. It names the call and says what is lost, what restarts or what the device
keeps. Cancel is the default (Enter, Escape). The question goes when the device or the panel goes.

- The gate's policy decides what asks (AI-3), as in DEV-27: destructive, permanent, reset and persist.
- Each device panel calls on an asking caller of its own. Past `ASKING_MAX` open ones a panel's calls run at once, and
  its foot says so.
- Every panel of `role_panel!` has it; no panel builds a question of its own.
- The palette and shortcuts still run these calls without asking.
