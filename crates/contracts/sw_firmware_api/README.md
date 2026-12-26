# sw_firmware_api

Firmware commands: the latest release for the devices, what each of them records or drives, and their update one after
another.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `firmware`
(DEV-4). Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size: every
list and text has a named `_MAX`. `sw_commands` serves it with the updater the app gives; a browser has none.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
