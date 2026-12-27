---
id: I2C-4
title: Bus tile
status: wip
summary: One tile per bus turns it on, scans it, and says why it does not work.
code:
  - crates/ui/sw_i2c_ui/src/bus.rs
  - crates/ui/sw_i2c_ui/src/state.rs
  - crates/ui/sw_i2c_ui/src/tile.rs
  - crates/domain/sw_i2c/src/bench.rs
  - crates/domain/sw_i2c/src/control.rs
tests:
  - crates/ui/sw_i2c_ui/tests/it/tile.rs
related: [I2C-1, I2C-3]
---

- Done: the frame of the tile, which draws nothing yet: `TileBus` sends the requests of all pieces one at a time and
  holds what they share. The commander (I2C-1) stays until the pieces replace it.
- Done: where a bus stands is one of off, on, held, no level, stuck and away (`BusState`). On a Portwright the pins say
  it; elsewhere the lines and the bus's refusals do.
- Done: a project keeps a bus's speed, pull-ups, chips, saved transactions and timers in `files/i2c/<role>/<bus>.toml`.
  It never keeps that a bus is on, that a timer runs, or a level.
- Done: `library.chips_at` answers which chips may sit at an address.
- Missing: the wires, turning on and scanning by a click, and the chips with their check and name.
- Missing: the line for one transaction, the last and the saved ones.
- Missing: more than one chip in the list of usual addresses.
