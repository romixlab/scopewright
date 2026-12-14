# sw_fake_device

A fake device in memory that serves the Portwright interface with a fixed clock, for tests without hardware.

Layer `tests`. `FakePortwright` serves the part of Portwright's API the tests need, with the effects Portwright
declares: `plug.vbus_cycle` actuates, `plug.vbus` reads. It mounts as a wire_weaver mount backend, so a test
reaches it as `devices.<role>` through the command API's gate, and it records each power cycle with the principal
the call ran for.

Its plug and its two UARTs serve streams for recordings: `plug.current`, a series; `plug.port`, a state;
`uart[].received`, plain; `uart[].level`, stamped with a device time; `uart[].bytes`, counted. A test feeds them with
`FakePlug::measure`, `FakePlug::bring`, `FakeUart::receive` and `FakeUart::change`. Every stream starts at the first
item fed, so no test waits for a recording to open it.

`FakeNumbers`, a second device, serves `numbered`, a counted stream that resumes from a cursor, and `written`, a
sink that actuates and keeps the numbers it gets.
