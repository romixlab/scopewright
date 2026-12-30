# sw_net_api

Network commands: the packets of a capture by a display filter, one packet in full, and the fields a filter names.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `net`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size. The headers and the
connections of a capture are tracks of their own, which the reads of `capture` page like any other.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
