# sw_charts_api

Chart commands: a chart of numbers from its description as JSON, read or written to an SVG, PDF or PNG file.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `charts`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size. The description
is that of vhrd_egui's `ve_chart_doc`: this contract names none of its kinds, so a kind added there is drawn here as it
is.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
