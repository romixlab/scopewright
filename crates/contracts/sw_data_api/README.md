# sw_data_api

Data commands: what a project keeps beside its recordings, tables, grids, files, scripts and settings, listed, read,
made and taken out.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `data`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size: a long answer
says what it left out and how to ask for the rest.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
