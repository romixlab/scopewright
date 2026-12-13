# sw_hub_testkit

A real WireWeaver hub in a directory of its own with one device behind it, for the tests of the code that reaches the
hub.

Layer `tests`. `TestHub::start` runs the hub on the test's tokio runtime, at a socket in a temporary directory, so it
never meets the hub of the person who runs the tests. Its one device lives in the test's process, serves the standard
`FirmwareInfo` and `Indication` traits, and counts how often it was asked to blink. The hub also lists the USB devices
of the PC, so a test looks its device up by key and never counts the list.
