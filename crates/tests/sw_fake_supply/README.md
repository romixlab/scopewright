# sw_fake_supply

A fake bench supply in memory with a part for each control of a panel, whose readings a test sets, for tests without hardware.

Layer `tests`. `FakeSupply` has a voltage, a current limit and a switch to set. A test sets what it measures with
`FakeSupply::measure`. `output.clear_log` destroys and `restart` resets; it counts both (`FakeSupply::clears`,
`FakeSupply::restarts`).
