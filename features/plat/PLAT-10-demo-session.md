---
id: PLAT-10
title: Demo dongle
status: done
summary: "*Try the demo* also connects a pretend Portwright until the demo closes, so every device panel can be tried without hardware."
code:
  - crates/domain/sw_demo_dongle/src/dongle.rs
  - crates/domain/sw_demo_dongle/src/script.rs
  - crates/domain/sw_demo_dongle/src/mount.rs
  - crates/domain/sw_devices/src/demo.rs
  - crates/commands/sw_commands/src/demo_dongle.rs
tests:
  - crates/domain/sw_demo_dongle/tests/it/main.rs
  - crates/domain/sw_devices/tests/it/demo.rs
  - crates/tests/sw_commands_tests/tests/it/demo.rs
  - crates/product/scopewright/tests/it/devices.rs
related: [PLAT-60]
agents:
  area: devices
  can: Connect a pretend Portwright with Try the demo, to use the device panels without hardware.
  reach: [window]
  lacks: The demo that an agent opens has the recorded scenes alone, without this device.
  words: [mock, simulator, demo0]
---

- The dongle is Portwright's own mock in the app's process (`sw_demo_dongle`), reached through `sw_devices::DemoPort`
  as any device: no panel knows it is a demo.
- Its product is "portwright demo" and its role `demo0`, so a role that waits for a real dongle never takes it. Its
  serial, label, location and firmware name say demo too, and tracks recorded from it keep them.
- One thread at a time tells the followers of the port, so the listing they hear last is the newest.
- Only a person's `session.demo` plugs it in. An agent's demo has the scenes alone. Several demo sessions share one
  dongle; the last to close, or a quit, unplugs it and removes its role.
- A phone on its plug charges over USB PD and is put back about once a minute. The button, the signal on H3 and the
  log follow fixed tables, so the same start gives the same run. What a person set is never undone.
- `sw_commands::demo_dongle` moves its time on every 50 ms of the session's clock while a demo is open.
- It refuses a restart into the updater, so the Firmware panel says that it takes no update.
- Its log shows as bytes, as that of any dongle whose firmware file is not open.
- Counters and the clock items but `clock.now` are not served by the mock: their controls are off with the reason.
- The web has no demo dongle: the mock's connection needs a thread.
