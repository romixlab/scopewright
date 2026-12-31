---
id: DEV-27
title: Ask before dangerous calls
status: done
summary: In the view, a person's destructive or permanent call, or one with an effect the app doesn't know, asks first.
code:
  - crates/domain/sw_actors/src/ruling.rs
  - crates/domain/sw_commands/src/asking.rs
  - crates/ui/sw_tree_ui/src/question.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/asking.rs
  - crates/ui/sw_tree_ui/tests/it/questions.rs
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
- Other callers (the palette, shortcuts, other panels) still run these calls without asking (P2482#21dec-1253).
- Code: `sw_actors/src/ruling.rs`, `policy.rs`; `sw_commands/src/asking.rs`; `sw_tree_ui/src/question.rs`.
- Tests: `sw_commands_tests/tests/it/asking.rs`, `sw_tree_ui/tests/it/questions.rs`.
