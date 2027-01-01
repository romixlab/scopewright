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

`Hashed` stands in front of a fake and gives its API a hash, as a real device's has. `Hashed::becomes` is other firmware from
then on, and `Hashed::asked` lists the requests that reached the device.

`FakeNumbers`, a second device, serves `numbered`, a counted stream that resumes from a cursor, and `written`, a
sink that actuates and keeps the numbers it gets.

`FakeBench`, a fourth, serves `ww_lifecycle::LifecycleInfo` beside a supply and a motor a program can hold. A test sets
what it did last and who has a level (`FakeBench::acts`, `FakeBench::is_held`); it takes and refuses choices as the
device side of the trait does. `FakeBench::without_groups` is firmware that tells its last action alone,
and `FakeBench::choosing_at_once` older firmware that has `set_level` alone for a choice.

`FakeSupply`, a fifth, is a bench supply for panels: a voltage, a current limit and a switch to set, what it measures
(`FakeSupply::measure`), `output.clear_log`, which destroys, and `restart`, which resets. It counts both.
