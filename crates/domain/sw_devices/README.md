# sw_devices

Devices found through the WireWeaver hub: the list, labels, identity, firmware and board info, connection state.

Layer `domain`. Written so far:

- `HubPort`, the port the session reaches the WireWeaver hub through: the devices it finds, open, close, identify.
- `WwHub` (not on the web), that port to the running WireWeaver hub. It opens a device directly or through the hub, and
  lets the hub take over a device it holds directly.
- `Roles`, the session's roles: which device each is bound to, pins to a serial, and the project's labels. A device
  without a role gets one on arrival: its product's short name with a number.
- `FakeHub` (feature `test-support`), a hub in memory for tests.

`sw_commands` serves the `hub` commands over them.
