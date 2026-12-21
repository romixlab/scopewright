---
id: AI-3
title: Policies by effect
status: done
summary: Per actor, device and effect, a command runs, asks or is refused.
code:
  - crates/domain/sw_commands/src/gate.rs
  - crates/ui/sw_actors_ui/src/waiting.rs
tests:
  - crates/domain/sw_commands/tests/it
  - crates/ui/sw_actors_ui/tests/it
related: [PLAT-21]
---

A person may approve one action, grant a device for the session, or let an agent run fully on its own.

- The policy, grants, approvals held up to 5 minutes, the stop switch and path confinement live in `sw_actors`.
  The gate asks them on every call (`sw_commands/src/gate.rs`, `held.rs`).
- The Agents panel, the Agents tool and a widget, answers waiting calls, lists actors and grants, edits the policy
  and holds the one stop button (`sw_actors_ui`, PLAT-21).
- A call that starts to wait wakes the window: the Agents tool on the rail counts and blinks, and the bottom bar
  names the call (`sw_actors_ui/src/waiting.rs`).
- Command-api.md section 7 runs as a test (`sw_commands/tests/it`, `sw_actors_ui/tests/it`).
