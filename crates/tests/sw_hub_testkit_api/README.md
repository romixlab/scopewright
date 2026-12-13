# sw_hub_testkit_api

The API of the test hub's device: wire_weaver generates its server only outside the crate that declares it.

Layer `tests`. `HubTestDevice` holds the standard `FirmwareInfo` and `Indication` traits. `sw_hub_testkit` serves it.
