---
id: SPI-2
title: Watching an SPI bus
status: planned
summary: The transfers a device sees on its SPI bus, on the timeline.
code:
  - crates/contracts/sw_session_api/src/spi.rs
  - crates/domain/sw_spi_commands/src/watch.rs
related: [SPI-1, SPI-3, SPI-4]
---

- A device that can monitor its bus sends each transfer; it becomes the same item as one decoded from lines.
- Lost transfers are a gap. Watching never changes the configuration of the bus.
