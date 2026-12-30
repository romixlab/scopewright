# sw_devices

Devices found through the WireWeaver hub and directly: the list, labels, identity, firmware and board info, connection state, moves.

Layer `domain`. Written so far:

- `HubPort`, the port the session reaches the devices through: the devices found and where they were looked for,
  open, close, identify, move between direct and the hub.
- `WwHub` (not on the web), that port over wire_weaver's device list: the hub's devices while it runs, and those on USB,
  the LAN and in this process found directly. It opens a device directly or through the hub, and moves it between them;
  only a move into the hub starts one.
- `Roles`, the session's roles: which device each is bound to, pins to a serial, and the project's labels. A device
  without a role gets one on arrival: `pw0` from its API's short name, else `b135b`, `b135b_2` from its board, else its
  product's name with a number.
- `protected_levels`, the levels a program can arm through `ww_arming::Arming`, or hold on older firmware, with their rule and safe values;
  `Lifecycle` follows who has each one, `LevelNow` says it in words. It only reads.
- `FakeHub` (feature `test-support`), a hub in memory for tests.

`sw_commands` serves the `hub` commands over them.
