# sw_updates_api

Update commands: the running and kept releases, check, download, pause, switch, follow and restart.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `updates`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size: every list and
text has a named `_MAX`. The app implements the work with vhrd_egui's `ve_self_update`; `sw_commands` serves it.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
