---
id: SPI-3
title: Sending SPI transfers
status: planned
summary: Transfers sent on an SPI bus of a device, by a person, a script or an agent.
related: [SPI-1, SPI-2, SPI-4, AI-1]
---

- A send acts on a real bus, so an agent is asked as for an I2C write, and the act stands on the Who track.
- Each transfer sent stands on the bus's lane with what came back or why it failed.
- The configuration of the bus is its own command, never a side effect of a send.
