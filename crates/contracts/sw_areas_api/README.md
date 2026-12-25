# sw_areas_api

Area commands: what the person drew around in a window, listed, looked at, given to an agent and let go.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `areas`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size. Drawing has no
command: it is the person's own act.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
