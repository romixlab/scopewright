# sw_fake_device

A fake device in memory that serves the Portwright interface with a fixed clock, for tests without hardware.

Layer `tests`. `FakePortwright` serves the part of Portwright's API the tests need, with the effects Portwright
declares: `plug.vbus_cycle` actuates, `plug.vbus` reads. It mounts as a wire_weaver mount backend, so a test
reaches it as `devices.<role>` through the command API's gate, and it records each power cycle with the principal
the call ran for.

Its plug and its two consoles serve streams for recordings: `plug.current`, a series; `plug.port`, a state;
`console[].received`, plain; `console[].level`, stamped with a device time; `console[].bytes`, counted. A test feeds them with
`FakePlug::measure`, `FakePlug::bring`, `FakeConsole::receive` and `FakeConsole::change`. Every stream starts at the first
item fed, so no test waits for a recording to open it.

Its two UARTs serve `ww_uart::Uart` as `uart[]`: each keeps its line settings (`FakeUart::config`), refuses what
`FakeUart::capabilities` leaves out, and keeps the bytes and breaks sent to it (`FakeUart::sent`, `FakeUart::breaks`).
Its counted `rx` sends the chunks `FakeUart::receive` fed, with their positions, and resumes from a cursor.

`FakeNumbers`, a second device, serves `numbered`, a counted stream that resumes from a cursor, and `written`, a
sink that actuates and keeps the numbers it gets.

`FakeBench`, a fourth, serves `ww_lifecycle::LifecycleInfo` beside a supply and a motor a program can hold. A test sets
what it did last and who holds a level (`FakeBench::acts`, `FakeBench::is_held`); it takes and refuses choices as the
device side of the trait does. `FakeBench::without_groups` is firmware that tells its last action alone.

`FakeBox`, a fifth, has mount slots: `hub`, and `ext` with the two of `EXT_NAMES`. A test loads a `FakeModule` there, in its
first version (`FakeModule::cast`) or its second (`FakeModule::tone`), takes it out, and hands `FakeBox::slots` to the
hub in memory.
