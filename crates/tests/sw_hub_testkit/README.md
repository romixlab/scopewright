# sw_hub_testkit

A real WireWeaver hub in a directory of its own with one device behind it, for the tests of the code that reaches the
hub.

Layer `tests`. `TestHub::start` runs the hub on the test's tokio runtime, at a socket in a temporary directory, so it
never meets the hub of the person who runs the tests. Its one device lives in the test's process, serves the standard
`FirmwareInfo`, `Indication` and `Clock` traits, and counts how often it was asked to blink. Its clock stands still at
`CLOCK`, and its two streams carry what the test sends, one of them stamped by that clock. The hub lists the device
once something opened it, and lists the USB devices of the PC too, so a test looks its device up by key and never
counts the list.

`NetworkDevice::start` serves the same device over a WebSocket on an address of this PC, as a device on the network
does, with no hub. `NetworkDevice::with_a_hole` sends
one of its parts by the name alone, as firmware does whose API crate is not public.

`SteeredNetworkDevice` has nothing but a clock, which runs and takes steer points: `steered` waits for the first one.

`ArmedDevice` has levels a program arms through `ww_arming::Arming`: `motor`, `axis[0]`, `axis[1]` and `fan`. The
generated server and `ww_device`'s table of armed levels answer, on a thread of its own and with no hub. A test arms and
disarms a level under a program's name, and moves the clock past a deadline; no real time decides anything.
`ArmedKind::Silent` is firmware that leaves the property `state` out.

`SupplyHub` is a hub with the simulated bench supply of wire_weaver behind it, whose two channels a program arms. A test
breaks the line to it, loses its pings, and disarms a channel as a person does. `SupplyKind` is firmware that arms, that
serves only the holds of before, or neither.
