# sw_fake_can_bus

A fake CAN adapter in memory with two buses a test feeds with frames, losses and errors, for tests without hardware.

Layer `tests`. `FakeCanBus` serves two buses with the interface of `ww_can_bus`. A test feeds a `FakeBus` with frames, losses,
errors and a status, and reads what was sent and how often a caller asked to change the bus.
