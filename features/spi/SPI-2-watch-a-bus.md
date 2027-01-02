---
id: SPI-2
title: Watching an SPI bus
status: wip
summary: The transfers a device sees on its SPI bus, on the timeline.
code:
  - crates/contracts/sw_session_api/src/spi.rs
  - crates/commands/sw_spi_commands/src
tests:
  - crates/commands/sw_spi_commands/src/frame.rs
  - crates/commands/sw_spi_commands/src/place.rs
  - crates/tests/sw_commands_tests/tests/it/spi_watch.rs
related: [SPI-1, SPI-3, SPI-4]
agents:
  area: buses
  can: Record every transfer that a device sees on its SPI bus, until the job is cancelled.
  reach: [session.spi.buses, session.spi.watch]
  words: [monitor, sniff]
---

- `session.spi.watch` opens the monitor of a bus and runs as a job until it is cancelled. The recording stays.
- Each transfer is the same item as one decoded from lines, on the lane `SPI` of its device and bus.
- It stands from chip select asserted to released, by the device's clock. A monitor tells no time of a word.
- A side without bytes was not watched. Sides of different length are a fault that the transfer names.
- A transfer the device cut says so. Lost transfers are a gap from the one before to the next.
- Watching never changes the configuration of the bus. A bus without a monitor is refused with the reason.
- A watch that saw no transfer leaves no lane.
