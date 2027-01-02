---
id: I2C-2
title: Transactions on the timeline
status: done
summary: Every call the session sends to an I2C bus is a span on the bus's track, from request to answer.
code:
  - crates/domain/sw_session/src/buses.rs
  - crates/commands/sw_commands/src/acting.rs
  - crates/commands/sw_commands/src/bus_calls.rs
  - crates/domain/sw_i2c/src/describe.rs
agents:
  area: buses
  can: Read back each I2C call the session sent, with its address, bytes, outcome and times.
  reach: [capture.items]
  lacks: Calls of another master need a logic analyzer on the lines.
  words: [NACK, transaction]
---

- Done: each call the session sends to an I2C bus, from any panel or agent, is an `I2cCall` span on the bus's `I2C`
  track of the current tape, from the request to its answer (`sw_session/src/buses.rs`,
  `sw_commands/src/acting.rs`). A bench tape opens when none is current.
- Done: `capture.tracks` lists it as `I2C i2c[0]`; its items read as `0x68 W 75 R 71` with the outcome in their
  fields. The timeline draws a span per call, coloured by outcome (`sw_i2c/src/describe.rs`).
