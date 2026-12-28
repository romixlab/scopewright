# sw_hub_testkit_api

The API of the test hub's device: wire_weaver generates its server only outside the crate that declares it.

Layer `tests`. `HubTestDevice` holds the standard `FirmwareInfo`, `Indication` and `Clock`
traits, a stream stamped by that clock and one without a time. `ArmedTestDevice` has levels
that mount `ww_arming::Arming`. `sw_hub_testkit` serves them.
