# sw_traffic_api

Live traffic commands: the network cards and USB buses of this PC, what a capture of them needs, and its start.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `traffic`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size. A capture records
what other people and programs send, so an agent is let through by the person each time. `capture.stop` ends it.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
