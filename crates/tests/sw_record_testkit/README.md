# sw_record_testkit

A session with a sound card, a power meter and a bus, all fakes a test feeds, for the tests of the inputs and the Record
panel.

Layer `tests`. `Bench` is the person's session with three devices: a fake UMC202HD under `SOUND`, whose blocks come only
as the test lets them out with `Bench::release`; a fake Portwright under `POWER`, whose plug measures what the test sets;
and another under `BUS`, whose UART receives what the test sends. `Bench::api` reaches all of it through the gate, as the
panel and an agent do.

The clock is the system's, because a sound card's take is placed on it. A panel takes its own clock, so a test of drawn
lengths hands it a fixed one.
