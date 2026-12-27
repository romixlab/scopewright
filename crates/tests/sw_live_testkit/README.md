# sw_live_testkit

A power meter's readings on a live track, pushed by a test with their times and gaps, for the tests of the small lanes.

Layer `tests`: dev-dependencies only. `LiveMeter` has a store in memory with one track, a current as the fake meter's API
describes it, added as a recording adds it.
