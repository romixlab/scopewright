---
id: I2C-4
title: Bus tile
status: done
summary: One tile per bus turns it on, scans it, and says why it does not work.
code:
  - crates/ui/sw_i2c_ui/src/bus.rs
  - crates/ui/sw_i2c_ui/src/state.rs
  - crates/ui/sw_i2c_ui/src/tile.rs
  - crates/ui/sw_i2c_ui/src/power.rs
  - crates/ui/sw_i2c_ui/src/wires.rs
  - crates/ui/sw_i2c_ui/src/chips.rs
  - crates/ui/sw_i2c_ui/src/pick.rs
  - crates/ui/sw_i2c_ui/src/line.rs
  - crates/ui/sw_i2c_ui/src/last.rs
  - crates/ui/sw_i2c_ui/src/saved.rs
  - crates/domain/sw_i2c/src/address.rs
  - crates/domain/sw_i2c/src/bench.rs
  - crates/domain/sw_i2c/src/sent.rs
  - crates/domain/sw_i2c/src/control.rs
tests:
  - crates/ui/sw_i2c_ui/tests/it/tile.rs
  - crates/ui/sw_i2c_ui/tests/it/wires.rs
  - crates/ui/sw_i2c_ui/tests/it/chips.rs
  - crates/ui/sw_i2c_ui/tests/it/line.rs
  - crates/ui/sw_i2c_ui/tests/it/pictures.rs
related: [I2C-1, I2C-3]
agents:
  area: buses
  can: Turn an I2C bus on, scan it, and see which chips may sit at an address.
  reach: [hub.connect, layouts.open_widget#i2c-commander, library.chips_at]
  words: [scan, address, pull-up, stuck bus]
---

- Done: the frame of the tile: `TileBus` sends the requests of all pieces one at a time and
  holds what they share.
- Done: where a bus stands is one of off, on, held, no level, stuck and away (`BusState`). On a Portwright the pins say
  it; elsewhere the lines and the bus's refusals do.
- Done: a project keeps a bus's speed, pull-ups, chips, saved transactions and timers in `files/i2c/<role>/<bus>.toml`.
  It never keeps that a bus is on, that a timer runs, or a level.
- Done: `library.chips_at` answers which chips may sit at an address.
- Done: the wires with the levels, the pull-ups and the chips; "Turn on and scan" step by step, stopped at the first
  refusal; each cause that keeps a bus from being used, with the step that helps.
- Done: the chips with their check, name and register map, and what usually sits at an address, 61 chips.
- Done: one transaction goes out without a row; the last ones come from the bus's lane, the saved ones from the project
  and this PC.
- Missing: who sent a transaction, which the lane does not say.
- Done: the wires and the power stand over two columns, the chips with their registers and the transactions; under
  700 points everything stands below each other. The tile took the place of the commander (I2C-1).
- Done: the state, the speed, Scan and Turn off stand in one bar. The other settings are open until the bus is on, then
  fold to one line.
- Done: each chip stands once, on the wires. Its check, map and removal stand in the row of the picked chip.
- Done: the last and the saved transactions share one place with a switch.
