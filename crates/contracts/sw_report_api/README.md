# sw_report_api

Report commands: a bug report about the app, filled in by an agent or a person and sent by the person alone.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `reports`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size. `sw_commands`
refuses `set`, `save`, `issue`, `send` and `open` to every actor but a person, whatever the policy says.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
