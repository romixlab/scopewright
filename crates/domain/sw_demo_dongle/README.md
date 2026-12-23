# sw_demo_dongle

The pretend dongle of *Try the demo* (PLAT-10): Portwright's own mock (`portwright_mock`) in this process, mounted as a
device.

Layer `domain`, no egui. On the web the crate is empty: the mock's connection needs a thread.

- `DemoPortwright` makes the dongle, for `sw_devices::DemoPort`. It says it is a demo in its product, serial, label,
  location and firmware. It has a phone on its plug that charges over USB PD.
- What happens on its bench (the button, the signal on H3, log lines, the phone put back) follows fixed tables in
  `script.rs`. The same start gives the same run, whatever the steps of `advance`.
- Its time stands still between two calls of `advance`. The session's clock calls it, only while a demo is open.
- It refuses a restart into the updater, so no firmware update can seem to happen.
- The script never undoes what a person set: an offer taken back stays back, a pin set as an output is left alone.

`Mount` runs any state of the mock and is what `sw_mock_portwright` gives to the tests.
