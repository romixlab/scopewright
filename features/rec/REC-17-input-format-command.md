---
id: REC-17
title: Inputs described over the command API
status: done
summary: A list tells each input's scale, state, users, rate choices and size a second, and a command sets the rate.
code:
  - crates/contracts/sw_session_api/src/inputs.rs
  - crates/domain/sw_commands/src/session/readings.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/readings.rs
related: [REC-14, REC-16, AI-1]
---

- `session.inputs.list` tells it, a row per input; `session.sources.list` keeps the names.
- `session.inputs.set_format` sets rate, bits and block of any source that offers a choice. Others refuse with the reason.
- A source that records refuses it.
