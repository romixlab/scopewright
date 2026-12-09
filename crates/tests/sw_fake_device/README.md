# sw_fake_device

A fake device in memory that serves the Portwright interface with a fixed clock, for tests without hardware.

Layer `tests`. `FakePortwright` serves the part of Portwright's API the tests need, with the effects Portwright
declares: `plug.vbus_cycle` actuates, `plug.vbus` reads. It mounts as a wire_weaver mount backend, so a test
reaches it as `devices.<role>` through the command API's gate, and it records each power cycle with the principal
the call ran for.
