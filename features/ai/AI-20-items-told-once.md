---
id: AI-20
title: Items told once
status: done
summary: Each item type's crate describes its items once, as a line, a label, a class, details and fields, for the timeline and agents alike.
code:
  - crates/foundation/sw_describe/src/lib.rs
  - crates/foundation/sw_describe/src/number.rs
  - crates/foundation/sw_describe/src/row.rs
  - crates/foundation/sw_item_text/src/lib.rs
  - crates/domain/sw_reader/src/decoders.rs
  - crates/domain/sw_reader/src/value.rs
  - crates/domain/sw_session/src/describe.rs
  - crates/domain/sw_i2c/src/describe.rs
  - crates/domain/sw_uart/src/describe.rs
  - crates/domain/sw_jobs/src/describe.rs
  - crates/domain/sw_can/src/describe.rs
  - crates/domain/sw_spi/src/describe.rs
  - crates/domain/sw_describers/src/lib.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/i2c.rs
agents:
  inside: how each kind of item is told as text
---

The crate that owns an item type tells its items through one `Describe` (`sw_describe/src/lib.rs`): a line, a
short label, a class, the rows of its details and its fields. The timeline draws them
(`sw_reader/src/decoders.rs`) and `capture.items` answers with them (`sw_reader/src/value.rs`). An agent reads an
item in its line; a card is titled by what the item is.

- A number is written by exact_units' `Field` with the decimals its field states, so nothing jumps from item to item.
- A row says its place in a card: a main one comes first, one is the value at the title's right, and one the title
  holds already is not said again. An outcome there is red only for trouble.

- Describers: acts (`sw_session/src/describe.rs`), I2C calls (`sw_i2c/src/describe.rs`), UART chunks
  (`sw_uart/src/describe.rs`), bursts (`sw_jobs/src/describe.rs`), CAN frames (`sw_can/src/describe.rs`) and SPI
  frames (`sw_spi/src/describe.rs`); `sw_commands/src/describe.rs` registers them.
- Tests: each describer's unit tests; `sw_timeline_ui/tests/it/i2c.rs` reads a transaction over MCP and in its
  tooltip.
