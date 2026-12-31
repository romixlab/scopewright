# sw_spi_ui

The panel of an SPI bus: its transfers, and one to send (SPI-4).

- `SpiPanel` shows the newest transfers of a bus, sent and watched, what went out beside what came in. It sends bytes typed in
  hex, starts and stops a watch of the bus, and sets the bus up.
- `SpiWidget` puts the panel in a tab. The device view opens it on a bus that serves `ww_spi::Spi`.

Opening the panel changes nothing on the device. Only its button "Set up the bus" changes the configuration.

Layer `ui`. The transfers are read from the project's store. Everything that acts goes through the command API.
