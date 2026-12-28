# sw_devices_ui

The Devices panel: the devices the WireWeaver hub finds, with role, label, serial number, firmware, state and route.

Layer `ui`. Written so far:

- `DevicesPanel`, a card per device: name and label it, find it by its LEDs, connect and disconnect it, keep its role for
  its serial number. Roles without a device are listed below. Every action is a `hub` command through the gate.
- A card also tells how the device protects its outputs: what it did last, which program has each level, and the safe
  values.
- `DevicesWidget`, the panel in the app's tiles.

The info panel, the settings editor and firmware update are not written yet (DEV-2, DEV-3, DEV-4).
