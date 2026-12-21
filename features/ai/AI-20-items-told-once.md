---
id: AI-20
title: Items told once
status: done
summary: Each item type's crate describes its items once, as a line, a label, a class, details and fields, for the timeline and agents alike.
code:
  - crates/domain/sw_capture/src/describing.rs
  - crates/ui/sw_timeline_ui/src/described.rs
  - crates/domain/sw_reader/src/value.rs
  - crates/domain/sw_session/src/describe.rs
  - crates/domain/sw_i2c/src/describe.rs
  - crates/domain/sw_uart/src/describe.rs
  - crates/domain/sw_jobs/src/describe.rs
  - crates/domain/sw_commands/src/describe.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/i2c.rs
---

The crate that owns an item type tells its items through one `Describe` (`sw_capture/src/describing.rs`): a line, a
short label, a class, the rows of its details and its fields. The timeline draws them
(`sw_timeline_ui/src/described.rs`) and `capture.items` answers with them (`sw_reader/src/value.rs`): an agent reads an
item in the line its tooltip is titled with.

- Describers: acts (`sw_session/src/describe.rs`), I2C calls (`sw_i2c/src/describe.rs`), UART chunks
  (`sw_uart/src/describe.rs`) and bursts (`sw_jobs/src/describe.rs`); `sw_commands/src/describe.rs` registers them.
- Tests: each describer's unit tests; `sw_timeline_ui/tests/it/i2c.rs` reads a transaction over MCP and in its
  tooltip.
