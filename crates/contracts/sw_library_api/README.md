# sw_library_api

Library commands: decoders, register maps, DBC files and command lists the app knows.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `library`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size: every list has a
named `_MAX`. The area's error enum wraps `LookupError` and `LimitError` of `sw_api_types`.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
