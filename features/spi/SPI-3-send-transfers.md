---
id: SPI-3
title: Sending SPI transfers
status: done
summary: Transfers sent on an SPI bus of a device, by a person, a script or an agent.
code:
  - crates/domain/sw_spi/src/bus.rs
  - crates/domain/sw_spi/src/call.rs
  - crates/commands/sw_commands/src/bus_calls.rs
  - crates/domain/sw_session/src/buses.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/spi_send.rs
related: [SPI-1, SPI-2, SPI-4, AI-1]
agents:
  area: buses
  can: Send SPI transfers by the device's own commands, each kept on the bus's lane with its answer.
  reach: [hub.connect, layouts.open_widget#spi-bus]
  words: [flash, full duplex]
---

- A send acts on a real bus, so an agent is asked as for an I2C write, and the act stands on the Who track.
- Each transfer sent stands on the bus's lane with what came back or why it failed.
- `transfer`, `write` and `transaction` of `ww_spi` are sent as any call of a device. A transaction is one transfer; a read
  in it has no word out, and a delay leaves nothing.
- A transfer of more than 512 words goes on in the next item.
- The configuration of the bus is its own command, never a side effect of a send. It makes no transfer, nor does chip select.
- Words are bytes until a configuration made through the app tells their size. The bus is never asked for it.
- The track of a bus is a source for a decoder, as that of an I2C bus is.
