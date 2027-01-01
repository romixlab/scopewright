---
id: SPI-4
title: SPI panel
status: wip
summary: An SPI bus has a panel with its transfers, bytes to send, a watch and the configuration.
code:
  - crates/ui/sw_spi_ui
tests:
  - crates/ui/sw_spi_ui/tests/it
related: [SPI-2, SPI-3]
agents:
  inside: the panel for the transfers and watches that SPI-2 and SPI-3 tell
---

- The device view opens it on a bus. Opening it changes nothing on the device.
- The newest 200 transfers of the bus stand in a list as they come, sent and watched, out and in side by side. The older ones
  are on the timeline.
- Bytes in hex to send; what came back stands beside them. A word of more than 8 bits is typed as its number.
- Watch and Stop, with the mode, bit order and word size to read the bus by. A bus without a monitor has Watch off and says why.
  A watch goes on when the panel closes; every panel lists the watches it did not start and can stop them.
- A change of the configuration is its own step with its own button. The panel shows what the bus answered to it.
- Missing: the configuration before this panel set the bus up, which `ww_spi` does not tell; the bus of a watch started
  elsewhere, which a job does not tell; transactions with a pause or a read of their own; a press of chip select by hand; lost
  frames as rows of the list.
- A transfer that came late to a recorded lane stands in its place in the list.
